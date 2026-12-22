//! The running game: state, legal choices, applying a choice, and the effect queue.
//!
//! Flow: `legal_choices` lists what the decision-maker may do, `apply` performs one
//! choice and then runs everything that follows automatically (automatic phase steps,
//! queued effects) until the next real decision or the end of the game.

use crate::error::GameError;
use crate::catalog::*;
use crate::rng::Rng;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Shared, immutable pack data. Two states are equal only if they use the same pack.
#[derive(Clone, Debug)]
pub struct GameRef(pub Arc<Game>);
impl PartialEq for GameRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.pack_hash == other.0.pack_hash
    }
}

/// A stable name for one card instance in one game. It is handed out when the game starts
/// (a random permutation, independent of the card's identity and of deck order) and never
/// changes while the card moves between zones or zones are reordered. Choices, questions
/// and views refer to cards by handle, never by position.
///
/// A handle is shown to a viewer only together with a card the viewer may see, or in a
/// choice that names that card (for example attacking a face-down board card, whose
/// position is public structure anyway). The opponent never sees the handle of a card in
/// your hand, so it cannot follow a hidden card from one move to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Handle(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AttackTarget {
    /// The player in seat `seat`.
    Player { seat: usize },
    Unit { card: Handle },
}

/// One thing a player can do. Cards are named by handle, so a choice means the same thing
/// to a person, a program and a replay file, however the zones are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Choice {
    /// Finish the current phase.
    EndPhase,
    /// Run the `action` (a play action of the ruleset) on the card `card` in its source zone.
    Play { action: usize, card: Handle },
    /// Run the attack `action`: the board card `attacker` attacks `target`.
    Attack { action: usize, attacker: Handle, target: AttackTarget },
    /// Answer an open question by picking one of its card options.
    Select { card: Handle },
    /// Answer an open yes/no question.
    Answer { yes: bool },
    /// Decline to respond in a response window.
    Pass,
    /// Run the attach action `action`: attach the pool card `card` to your unit `target`.
    Attach { action: usize, card: Handle, target: Handle },
    /// In a response window with a redirect option: change the target of the action to your
    /// unit `card`.
    Redirect { card: Handle },
    /// In a response window with a counter option: discard the card `card` from your hand for
    /// its bonus.
    Counter { card: Handle },
    CounterTo { card: Handle, target: Handle },
    /// Setup question "who moves first": the seat that does.
    Seat { seat: usize },
    /// Trigger-ordering question: resolve this effect (`effect` of the card `card`) next.
    Trigger { card: Handle, effect: usize },
    /// Start the `activate` ability `effect` of your unit `card`.
    Activate { card: Handle, effect: usize },
    /// "Choose one" question: carry out option `index` (0 is the first).
    Mode { index: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum EndReason {
    CounterLoss { counter: String },
    DeckOut,
    TurnLimit,
    /// A player was dealt damage with an empty damage zone.
    DamageOut,
    /// A rules family's own end: a player reached the target score (or won the single scored hand).
    Score,
    /// One action ran past the ruleset's step budget (effects that keep triggering each other): a draw.
    Loop,
    /// A card's effect made a player win (rule 1-2-5).
    Effect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResult {
    /// `None` is a draw.
    pub winner: Option<usize>,
    pub reason: EndReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardInst {
    pub(crate) def: usize,
    pub(crate) rested: bool,
    /// Temporary stat bonuses, cleared by the `expire-bonuses` step.
    pub(crate) mods: Vec<(usize, i64)>,
    /// Temporary stat bonuses that last until the battle in progress is over (`until-end-of-battle`).
    pub(crate) battle_mods: Vec<(usize, i64)>,
    pub(crate) handle: Handle,
    /// Cards attached to this card (resource cards spent on it), in attach order.
    pub(crate) attached: Vec<CardInst>,
    /// The turn number in which the card last arrived on the board (0: it never did).
    pub(crate) entered: u32,
    /// In a hidden zone only: the card lies face up there, so everyone knows what it is.
    pub(crate) face_up: bool,
    /// Keyword flags granted for a while: (flag index, lasts only until the end of the battle in progress).
    pub(crate) grants: Vec<(usize, bool)>,
    /// Stat bonuses that outlast the turn: (stat, amount, turn number at whose `expire-bonuses` step they end).
    pub(crate) lasting_mods: Vec<(usize, i64, u32, Option<ExpiryOrigin>)>,
    /// Keyword flags granted beyond the turn: (flag index, turn number at whose `expire-bonuses` step they end).
    pub(crate) lasting_grants: Vec<(usize, u32, Option<ExpiryOrigin>)>,
    /// Base values set by effects: (stat, value, turn number at whose `expire-bonuses` step it ends; `BASE_UNTIL_BATTLE` for a value
    /// that lasts until the battle in progress is over). The highest one per stat applies.
    pub(crate) base_sets: Vec<StatSet>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StatSet {
    pub stat: usize,
    pub value: i64,
    pub until: u32,
    pub fixed: bool,
    pub origin: Option<ExpiryOrigin>,
}

impl StatSet {
    fn base(stat: usize, value: i64, until: u32, origin: Option<ExpiryOrigin>) -> Self {
        Self { stat, value, until, fixed: false, origin }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExpiryOrigin {
    pub group: u64,
    pub controller: usize,
    pub def: usize,
    pub effect: usize,
}

impl ExpiryOrigin {
    pub(crate) fn valid(self, game: &Game, players: usize) -> bool {
        (1..u64::MAX).contains(&self.group) && self.controller < players && game.cards.get(self.def).is_some_and(|card| self.effect < card.effects.len())
    }
}

impl CardInst {
    pub(crate) fn new(def: usize, handle: Handle) -> CardInst {
        CardInst {
            def,
            rested: false,
            mods: Vec::new(),
            battle_mods: Vec::new(),
            handle,
            attached: Vec::new(),
            entered: 0,
            face_up: false,
            grants: Vec::new(),
            lasting_mods: Vec::new(),
            lasting_grants: Vec::new(),
            base_sets: Vec::new(),
        }
    }
    /// Forget everything temporary (a card that changes zones is a new object).
    pub(crate) fn clear_temp(&mut self) {
        self.mods.clear();
        self.battle_mods.clear();
        self.grants.clear();
        self.lasting_mods.clear();
        self.lasting_grants.clear();
        self.base_sets.clear();
    }
    /// The base value of a stat: the printed one, or the highest one an effect set (rules 4-9-2, 4-9-2-1).
    pub(crate) fn base(&self, cards: &[Arc<CardDef>], stat: usize) -> i64 {
        self.base_sets.iter().filter(|set| set.stat == stat && !set.fixed).map(|set| set.value).max().unwrap_or(cards[self.def].stats[stat])
    }

    fn fixed_value(&self, stat: usize) -> Option<i64> {
        self.base_sets.iter().rev().find(|set| set.stat == stat && set.fixed).map(|set| set.value)
    }
    /// Has the card been granted the flag `fi` (for the turn, the battle or longer)?
    pub(crate) fn granted(&self, fi: usize) -> bool {
        self.grants.iter().any(|(g, _)| *g == fi) || self.lasting_grants.iter().any(|(g, _, _)| *g == fi)
    }
    /// The granted flags, each once per grant (for the turn, the battle or longer).
    #[cfg(test)]
    pub(crate) fn granted_flags(&self) -> impl Iterator<Item = usize> + '_ {
        self.grants.iter().map(|(g, _)| *g).chain(self.lasting_grants.iter().map(|(g, _, _)| *g))
    }
}

/// The `until` of a base value that lasts only until the battle in progress is over ("during this battle", rule 7-1-5-3).
pub(crate) const BASE_UNTIL_BATTLE: u32 = u32::MAX;
/// The `until` of a bonus or status that lasts while the card stays on the field (`while-on-field`): never reached by a turn.
pub(crate) const UNTIL_LEFT: u32 = u32::MAX;

const END_PHASE_DEADLINE: u32 = 1 << 31;

pub(crate) fn split_deadline(until: u32) -> (u32, bool) {
    if until != u32::MAX && until & END_PHASE_DEADLINE != 0 {
        (until & !END_PHASE_DEADLINE, true)
    } else {
        (until, false)
    }
}

pub(crate) fn join_deadline(turn: u32, end_phase: bool) -> u32 {
    if end_phase { turn | END_PHASE_DEADLINE } else { turn }
}

fn deadline_order(until: u32) -> (u32, bool) {
    let (turn, early) = split_deadline(until);
    (if early { turn.saturating_add(1) } else { turn }, !early)
}

/// An `activate` ability that was already used this turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Used {
    /// Once per card instance: the card and the effect number.
    Card(Handle, usize),
    /// Once per card name: the first card with that name (`name_group`) and the effect number.
    Name(usize, usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerState {
    pub(crate) zones: Vec<Vec<CardInst>>,
    pub(crate) counters: Vec<i64>,
    /// What this player has learned about the bottom of their own library: handles in order
    /// from top to bottom, always a suffix of the library (cleared by a shuffle). Set when a
    /// "look at the top" effect puts cards on the bottom in an order the player chose.
    pub(crate) known_bottom: Vec<Handle>,
    /// Known prefix of the owner's library (cards privately put there).
    pub(crate) known_top: Vec<Handle>,
    /// Rules the player is bound by for a while.
    pub(crate) rules: Vec<RuleRef>,
    /// Effects of this player kept for the end of a turn ("at the end of this turn, ..."), in the order they were made.
    pub(crate) delayed: Vec<DelayedRef>,
    /// The library ran out this turn under a leader's rule that the player loses at the end of that turn (rule 1-3-1).
    pub(crate) deck_out_pending: bool,
    /// What happened to this player this turn that a condition may read (`Cond::ThisTurn`; kept only when such a condition exists
    /// in the pack), cleared when a turn begins.
    pub(crate) turn_log: Vec<TurnMark>,
    /// Turns this player takes right after the current one (`Block::ExtraTurn`).
    pub(crate) extra_turns: u32,
}

/// One thing that happened this turn: an Event `def` activated, a card `def` K.O.'d, or a battle of the unit `unit` against the card
/// `def` of the player `other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TurnMark {
    pub kind: MarkKind,
    pub def: usize,
    pub unit: Option<Handle>,
    pub other: usize,
}

/// An effect kept for the end of the turn: the `delayed` block that made it (card definition, effect, action index of the
/// `Delayed` block), the effect's own card and "that card" when it was made, and the turn at whose end it runs (rule 6-6-1-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DelayedRef {
    pub def: usize,
    pub effect: usize,
    pub action: usize,
    pub source: Handle,
    pub chosen: Option<Handle>,
    pub turn: u32,
}

impl DelayedRef {
    /// The kept blocks (from just after the `Delayed` block to its `Stop`).
    pub(crate) fn blocks<'g>(&self, game: &'g Game) -> &'g [Block] {
        let actions = &game.cards[self.def].effects[self.effect].actions;
        match actions.get(self.action) {
            Some(Block::Delayed { end, .. }) => &actions[self.action + 1..end.saturating_sub(1).max(self.action + 1)],
            _ => &[],
        }
    }
    /// When the kept blocks run.
    pub(crate) fn at(&self, game: &Game) -> DelayedAt {
        match game.cards[self.def].effects[self.effect].actions.get(self.action) {
            Some(Block::Delayed { at, .. }) => *at,
            _ => DelayedAt::EndOfTurn,
        }
    }
    /// Is the kept effect about its own card, or about "that card"? Such an effect is forgotten when that card changes zones.
    pub(crate) fn binds(&self, game: &Game) -> (bool, bool) {
        let b = self.blocks(game);
        (b.iter().any(|x| x.refers_to_source()), b.iter().any(|x| x.refers_to_that_card()))
    }
    pub(crate) fn save(&self, game: &Game) -> crate::save::DelayedSave {
        crate::save::DelayedSave { card: game.cards[self.def].id.clone(), effect: self.effect, action: self.action, source: self.source, chosen: self.chosen, turn: self.turn }
    }
    /// Check a saved kept effect against the pack and the position (`None` if it names no `delayed` block, a card that does not
    /// exist or a turn other than the current one).
    pub(crate) fn load(game: &Game, d: &crate::save::DelayedSave, exists: &dyn Fn(Handle) -> bool, turn: u32) -> Option<DelayedRef> {
        let def = *game.card_index.get(&d.card)?;
        let at = match game.cards[def].effects.get(d.effect).and_then(|e| e.actions.get(d.action)) {
            Some(Block::Delayed { at, .. }) => *at,
            _ => return None,
        };
        // an effect kept for the start of a later Main Phase names that turn (at most one round of turns ahead); the others, this turn
        let turn_ok = match at {
            DelayedAt::MainStart(_) => d.turn > turn.saturating_sub(1) && d.turn <= turn.saturating_add(2 * game.ruleset.players as u32 + 2),
            _ => d.turn == turn,
        };
        (turn_ok && exists(d.source) && d.chosen.is_none_or(exists))
            .then_some(DelayedRef { def, effect: d.effect, action: d.action, source: d.source, chosen: d.chosen, turn: d.turn })
    }
}

/// A rule a player is bound by: the `player-rule` block that made it (card definition, effect, action), the controller of that effect,
/// and the turn at whose `expire-bonuses` step it ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RuleRef {
    pub def: usize,
    pub effect: usize,
    pub action: usize,
    pub controller: usize,
    pub until: u32,
    pub eligible: Option<Vec<Handle>>,
    pub origin: Option<ExpiryOrigin>,
}

pub(crate) fn replacement_snapshot_zone(ruleset: &Ruleset, zone: usize) -> bool {
    ruleset.zones[zone].visibility == Visibility::Public
        && (zone == ruleset.roles.board || Some(zone) == ruleset.roles.primary_unit || Some(zone) == ruleset.roles.support_zone)
}

impl RuleRef {
    /// The rule (the block is checked to be a `player-rule` when the reference is made).
    pub(crate) fn rule<'g>(&self, game: &'g Game) -> &'g PlayerRule {
        match &game.cards[self.def].effects[self.effect].actions[self.action] {
            Block::PlayerRule { rule, .. } => rule,
            _ => unreachable!("a rule reference names a player-rule block"),
        }
    }
    pub(crate) fn save(&self, game: &Game) -> crate::save::RuleSave {
        let (until_turn, until_end_phase) = split_deadline(self.until);
        crate::save::RuleSave { card: game.cards[self.def].id.clone(), effect: self.effect, action: self.action, controller: self.controller, until_turn, until_end_phase, eligible: self.eligible.clone(), origin: self.origin }
    }
    /// Check a saved rule against the pack (`None` if it names no `player-rule` block or an impossible turn or player).
    pub(crate) fn load(game: &Game, r: &crate::save::RuleSave, players: usize, turn: u32) -> Option<RuleRef> {
        let def = *game.card_index.get(&r.card)?;
        let Some(Block::PlayerRule { rule, .. }) = game.cards[def].effects.get(r.effect).and_then(|e| e.actions.get(r.action)) else { return None };
        let ok = matches!(rule, PlayerRule::Replace { snapshot: true, .. }) == r.eligible.is_some();
        let in_range = r.until_turn >= turn && r.until_turn <= turn.saturating_add(2 * players as u32 + 2);
        let origin_ok = r.origin.is_none_or(|origin| origin.valid(game, players) && origin.controller == r.controller && origin.def == def && origin.effect == r.effect);
        (ok && r.controller < players && in_range && origin_ok).then(|| RuleRef { def, effect: r.effect, action: r.action, controller: r.controller, until: join_deadline(r.until_turn, r.until_end_phase), eligible: r.eligible.clone(), origin: r.origin })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetRef {
    Player(usize),
    Unit(Handle),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EffectTask {
    pub player: usize,
    pub source: Handle,
    pub def: usize,
    pub effect: usize,
    /// 0 = not started, 1 = waiting on the cost question, 2 = running actions, 3 = choosing the cards of a
    /// discard cost (`sub` counts them).
    pub stage: u8,
    pub action: usize,
    /// Progress inside a repeated action (for example discard 2).
    pub sub: u32,
    /// The card the latest step of this effect acted on (a pick, a target, the attacked unit): "that card" for a later step.
    pub chosen: Option<Handle>,
    /// The number the controller chose in this effect ("choose a cost"), for a later step.
    pub number: Option<i64>,
    pub expiry_group: Option<u64>,
}

pub type Replacement = (usize, Option<usize>, Handle);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacementProgress {
    pub declined: Vec<Replacement>,
    pub selected: Option<Replacement>,
}

pub(crate) struct GroupOffer {
    pub player: usize,
    pub replacement: Replacement,
    members: Vec<Handle>,
    own: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupProtection {
    pub offered: Vec<(usize, Replacement)>,
    pub affected: Vec<Handle>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub count: bool,
}

impl GroupProtection {
    pub(crate) fn is_empty(&self) -> bool {
        self.offered.is_empty() && self.affected.is_empty() && !self.count
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Task {
    Effect(EffectTask),
    /// An attack waiting to be carried out. `bonus` is the defence added by counters so far;
    /// `redirects` counts how often its target was changed. `step` (ruleset `battle_end_steps`): 0 the attack is still to be
    /// carried out, 1 the damage step is over and the effects it set off are resolving, 2 the end-of-battle effects are resolving
    /// (rules 7-1-4, 7-1-5); the battle and its battle-long effects end when step 2 is done. Step 3 skips damage.
    /// `held_blocker`: the attacked unit already had what a block window's redirect asks of a blocker (a [Blocker] flag) when it became the
    /// target. No longer read by the rules: since the owner-approved ruling of 2026-12-05 the attacked card can never block for itself
    /// (CR 10-1-4-1 "one of your other cards"), whenever it got the keyword. Still recorded so saves and state hashes stay unchanged.
    Battle { player: usize, source: Handle, target: TargetRef, action: usize, bonus: i64, redirects: u32, step: u8, held_blocker: bool },
    /// The game's setup steps are running. `step` is the step in progress, `pos` its progress
    /// (for a mulligan: how many players have been asked).
    Setup { step: usize, pos: usize },
    /// A player is ordering the triggers an event queued for them: `chosen` are in the order
    /// they will resolve, `rest` still wait to be placed.
    Order { player: usize, chosen: Vec<EffectTask>, rest: Vec<EffectTask> },
    /// An open response window. `responders` are asked in turn starting at `pos`; every
    /// response resets `passes`; the window closes when `passes` reaches the number of
    /// responders (everybody passed in a row).
    /// `depth` is 0 for a window opened by an action and one more for each window it is nested in.
    Window { window: usize, actor: usize, responders: Vec<usize>, pos: usize, passes: usize, depth: u32 },
    /// A card just left a damage zone with `triggers` on: its owner is always asked whether to use
    /// its `on-taken` effects, whether or not the card has any (so the question reveals nothing).
    Taken { player: usize, source: Handle, def: usize },
    FinishTaken { player: usize, source: Handle },
    ClearReveals(Vec<Handle>),
    DamageTriggers(Vec<EffectTask>),
    EntryTriggers(Vec<EffectTask>),
    /// A card is about to enter play (it still lies in its zone): if the board is full the player first
    /// chooses a unit to send away (`replace_on_play`). `action` is the play action whose windows open
    /// afterwards (none for a card played by an effect); `fire_play` says whether its `on-play` effects fire.
    /// `rested`: the card enters tired (a card played rested by an effect).
    Enter { player: usize, card: Handle, action: Option<usize>, fire_play: bool, rested: bool, grouped: bool },
    /// The rest of a damage being dealt one point at a time (ruleset `damage_one_at_a_time`): `left` points still to deal to
    /// `player`, after the question about the card the last point took (rules 4-6-2-2, 7-1-4-1-1-3, 8-6-2-1). `banish` as for the
    /// whole damage; `was_empty`: the damage zone was empty when the damage began (`survive-on-last`).
    Damage { player: usize, left: u32, discard_damage_cards: bool, was_empty: bool },
    /// A card on the field would leave it (`leaving`) and a replacement effect of its owner `player` could apply instead (rule
    /// 8-1-3-4): the owner is asked whether to trash a hand card instead. `tried` replacement effects were already declined (in the
    /// order of `replacements`); when none is left the card leaves.
    Replace { player: usize, target: Handle, leaving: Leaving, tried: u32, payment: bool, applying: bool, order: Option<ReplacementProgress> },
    DestroyGroup { remaining: Vec<(usize, Handle)>, confirmed: Vec<(usize, Handle)>, protection: GroupProtection },
    /// An attack whose controller must first trash `left` more cards from their hand (a unit with an attack cost, flag meaning
    /// `attack-cost-discard`, open question 99): the attack is carried out once they are trashed. Nothing of the attack has happened
    /// yet (the unit is not rested, no effect has activated).
    AttackCost { player: usize, action: usize, attacker: Handle, target: TargetRef, left: u32 },
    AttackPayment { player: usize, action: usize, attacker: Handle, target: TargetRef, flags: Vec<usize>, legacy_discard: u32, cursor: CostCursor },
}

pub(crate) const BATTLE_INTERRUPTED: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostCursor {
    pub part: usize,
    pub sub: u32,
    pub chosen: Option<Handle>,
}

impl CostCursor {
    fn next(&mut self) {
        self.part += 1;
        self.sub = 0;
    }
}

pub(crate) enum CostStep {
    Ask(Prompt),
    TakeBuffer { to: usize, bottom: bool },
    /// Turn the top (or the bottom) card of the damage zone face up or down: the only end that can be turned.
    TurnBuffer { up: bool, bottom: bool },
    PlaceLast(Handle),
    ReturnFinished(u32),
    Next,
    Done,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    PayCost,
    Discard,
    Target,
    TakeTop,
    /// A response window: pass, play a response card, redirect or counter.
    Respond,
    /// Setup: who moves first.
    FirstPlayer,
    /// Setup: mulligan or keep.
    Mulligan,
    /// Order the player's own queued triggers.
    Order,
    /// Use the `on-taken` effects of a card just taken from the damage zone, yes or no.
    Taken,
    /// Search a zone for a card matching a filter (or take none).
    Search,
    /// Put one of the cards just looked at on the bottom of the library (the next one in the order chosen).
    BottomOrder,
    /// Pick one more card for an "up to N" selector (or stop).
    Pick,
    /// The board is full: choose the unit to send away so the played card can enter.
    Replace,
    /// Choose a card to discard as (part of) a cost.
    CostDiscard,
    /// Choose one of your cards to pay a `choose` part of a cost.
    CostPick,
    /// Take the top card (yes) or the bottom card (no) of your damage zone to pay a cost.
    TopOrBottom,
    /// Choose which of several lists of actions an effect carries out (`Opt::Mode`).
    ChooseOne,
    /// "Up to N": how many cards the effect moves (`Opt::Mode(k)` is k), or for a draw whether to draw one more (0 or 1).
    HowMany,
    /// Arrange the cards just looked at on top of the library: the next one from the top down.
    TopOrder,
    /// The cards just looked at (in their chosen order) stay on top of the library (yes) or all go to its bottom (no).
    PlaceEnd,
    /// Several effects of the player were kept for the end of this turn: which one is processed next (`Opt::Mode(k)`: the k-th
    /// of them, in the order they were made; rule 6-6-1-2).
    DelayedOrder,
    /// Look at the top Life card of which player (`Opt::Mode`: 0 none, 1 your own, 2 your opponent's).
    LookBuffer,
    /// The top Life card just looked at (`Opt::Card`, shown to the asked player): leave it on top, or (`Opt::No`) put it at the bottom.
    BufferPlace,
    /// Looking at all the Life cards: the next one to place at the top of the deck (`Opt::Card`).
    BufferToLibrary,
    /// Looking at all the Life cards: the next one from the top down (`Opt::Card`).
    BufferOrder,
    /// A card of the player would leave the field and a replacement effect may apply: trash one of these hand cards instead
    /// (`Opt::Card`), or let it leave (`Opt::No`) (rule 8-1-3-4, 8-1-3-4-1).
    ReplaceInstead,
    /// A card of the player would leave the field and a replacement effect (other than "trash 1 card from your hand instead") may
    /// apply: carry out its replacing action instead (`Opt::Yes`), or not (`Opt::No`) (rules 8-1-3-4, 8-1-3-4-1).
    ReplaceMay,
    /// "You may ...": do the optional part of the effect (yes) or skip it (no).
    May,
    /// "Choose a cost": a number (`Opt::Mode(k)` is the number k, from the block's `min` to its `max`).
    ChooseNumber,
    /// The cards a `peek` block shows (`Opt::Card`, top first, named to the asked player only); any answer goes on.
    Peek,
    /// Return one of your resource cards to the resource deck (`Opt::Card`: a tired or an untired card of the attach pool, or a card
    /// attached to a unit; equal choices are offered once).
    ReturnResource,
    /// A cost with alternatives ("trash X or Y"): which one to pay (`Opt::Mode(k)`: the k-th; only those that can be paid).
    CostAlternative,
    /// Moving given DON!! cards: the unit to give them to (`Opt::Card`), then the next given card to move (`Opt::Card`) or no more
    /// (`Opt::No`); as a cost (`detach_chosen`), the next given card to return to the cost area.
    MoveGiven,
    /// Two cards picked to be played ("play 1 card and play the other card rested"): which one enters normally (`Opt::Card`); the
    /// other enters rested.
    PlayFirst,
    BlindHand,
    ArrangeHand,
    ReplacementOrder,
    EndPhaseOrder,
    /// Resource cards that differ (a format's resource variant among plain ones) were rested, readied, given or returned by a
    /// rule that names only how many: which ones (`Opt::Card`, one card of each kind still open; see `ResourcePick`).
    ResourcePick,
}

/// What a rule did to the resource cards a `ResourcePick` asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickKind {
    /// Rested to pay a cost or by an effect.
    Rest,
    /// Readied by an effect.
    Ready,
    /// Given to a unit.
    Give,
    /// Returned to the resource deck.
    Return,
}

/// A rule rested, readied, gave or returned `taken.len()` of the alike resource cards `candidates` of player `owner` without
/// asking which: when the candidates are not all the same card, `decider` chooses (one card of each kind at a time; choosing a
/// card of the largest kind takes as many of that kind as are still wanted). The rule already used the first cards; the
/// choice swaps which cards those are. Cards are alike when they have no temporary status (so only their card differs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResourcePick {
    pub decider: usize,
    pub owner: usize,
    pub kind: PickKind,
    /// Presentation only. Payment and effect rests use the same rules and replay answers.
    pub payment: bool,
    pub candidates: Vec<Handle>,
    pub taken: Vec<Handle>,
    pub chosen: Vec<Handle>,
}

const BLIND_SELECT: u32 = 65_536;
pub(crate) const START_EFFECTS_ACTIVE: usize = 1 << MAX_PLAYERS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opt {
    Yes,
    No,
    /// A card, named by handle (a hand card to discard, a unit to target, a top card).
    Card(Handle),
    /// Pass in a response window.
    Pass,
    /// A unit to redirect the attack to.
    Redirect(Handle),
    /// A hand card to discard as a counter.
    Counter(Handle),
    CounterTo { card: Handle, target: Handle },
    Seat(usize),
    Trigger { card: Handle, effect: usize },
    /// An option of a "choose one" question (0 is the first).
    Mode(usize),
}

impl Opt {
    /// The choice that selects this option.
    pub(crate) fn choice(&self) -> Choice {
        match *self {
            Opt::Yes => Choice::Answer { yes: true },
            Opt::No => Choice::Answer { yes: false },
            Opt::Card(card) => Choice::Select { card },
            Opt::Pass => Choice::Pass,
            Opt::Redirect(card) => Choice::Redirect { card },
            Opt::Counter(card) => Choice::Counter { card },
            Opt::CounterTo { card, target } => Choice::CounterTo { card, target },
            Opt::Seat(seat) => Choice::Seat { seat },
            Opt::Trigger { card, effect } => Choice::Trigger { card, effect },
            Opt::Mode(index) => Choice::Mode { index },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Prompt {
    pub player: usize,
    pub purpose: Purpose,
    pub options: Vec<Opt>,
    /// If there is exactly one option there is nothing to decide; take it.
    pub auto: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub(crate) game: GameRef,
    pub(crate) seed: u64,
    pub(crate) deck_ids: Vec<usize>,
    pub(crate) rng: Rng,
    pub(crate) turn: u32,
    pub(crate) active: usize,
    pub(crate) phase: usize,
    pub(crate) phase_started: bool,
    pub(crate) place_given_at_turn_start: Option<Handle>,
    /// Play and attack actions the active player has taken this turn.
    pub(crate) actions_this_turn: u32,
    pub(crate) players: Vec<PlayerState>,
    /// False once a player has lost (they are out of the game; turns skip them).
    pub(crate) alive: Vec<bool>,
    pub(crate) stack: Vec<Task>,
    pub(crate) prompt: Option<Prompt>,
    pub(crate) result: Option<GameResult>,
    pub(crate) history: Vec<Choice>,
    /// Only set during setup: who has run out of cards so far. Setup deals to both seats
    /// before anyone loses, so running out together is a draw.
    pub(crate) setup_deck_outs: Option<Vec<bool>>,
    /// Triggers queued by the event being processed; flushed onto the queue (possibly after
    /// asking their owner for an order) before anything else happens. Always empty between
    /// calls, so it is not part of a save.
    pub(crate) queued: Vec<EffectTask>,
    /// Cards taken from the damage zone by the event being processed (owner, handle, card), in the
    /// order they were taken; each becomes a `Taken` task when the event is over. Like `queued`
    /// it is always empty between calls.
    pub(crate) queued_taken: Vec<(usize, Handle, usize)>,
    /// The rest of a damage dealt one point at a time by the event being processed (player, points left, banish, was empty);
    /// it becomes a `Damage` task just below the taken card's question. Always empty between calls.
    pub(crate) queued_damage: Option<(usize, u32, bool, bool)>,
    /// The seat that moves first (set when setup ends).
    pub(crate) first_seat: usize,
    /// How many turns each seat has started (the current one included).
    pub(crate) turns_taken: Vec<u32>,
    /// `activate` abilities and once-per-turn triggered effects used this turn.
    pub(crate) used: Vec<Used>,
    /// The last phase is over and the end-of-turn effects are resolving; the next turn starts when the
    /// queue is empty.
    pub(crate) ending: bool,
    /// Task steps run by the action being applied (the loop guard; zero between calls, so not part of a save).
    pub(crate) steps: u32,
    pub(crate) audit: Option<Box<crate::audit::Trace>>,
    pub(crate) shuffled: Option<Vec<Handle>>,
    /// Questions about which resource cards a rule used, asked before anything else happens (see `ResourcePick`).
    pub(crate) resource_picks: Vec<ResourcePick>,
    /// The cards an "up to N" bonus has picked so far in the selection under way (each card is picked at most once).
    pub(crate) picked: Vec<Handle>,
    /// What cards remember for the rest of the turn (`Block::Remember`): `(the effect's own card, the card it remembers)`.
    pub(crate) memories: Vec<(Handle, Handle)>,
    /// Life cards an effect turned face up to reveal them (`reveal-top` from `life`): face down again once no effect is left.
    pub(crate) revealed_buffer: Vec<Handle>,
    pub(crate) cost_reveals: Vec<Handle>,
    /// The zone a card was played from, while its `on-card-played` event is being fired (always empty between calls).
    pub(crate) event_from: Option<usize>,
    /// A card just taken out of a damage zone (its owner and handle), until it is put in its new zone (`on-life-left`). Never set
    /// between two choices.
    pub(crate) buffer_leaving: Option<(usize, Handle)>,
    /// The state of a rules-family game (see `crate::family`); `None` for an ordinary pack. When set, every public
    /// method dispatches to it and the zone and effect fields above stay at their empty start values.
    pub(crate) family: Option<Box<crate::family::FamilyState>>,
}

/// The value of a stat on a card before continuous effects: base, temporary bonuses and the bonus of
/// each attached card (which may count only on its owner's turn), not yet clamped to the stat's minimum.
pub(crate) fn core_stat_unclamped(rs: &Ruleset, cards: &[Arc<CardDef>], inst: &CardInst, stat: usize, owner_turn: bool) -> i64 {
    if let Some(value) = inst.fixed_value(stat) {
        return value;
    }
    let base = inst.base(cards, stat);
    let base = if rs.stat_highest[stat] { base.max(cards[inst.def].stats[stat]) } else { base };
    let combine = |total: i64, value| if rs.stat_highest[stat] { total.max(value) } else { total.saturating_add(value) };
    let mut total = inst.mods.iter().chain(inst.battle_mods.iter()).filter(|(s, _)| *s == stat).fold(base, |acc, (_, a)| combine(acc, *a));
    total = inst.lasting_mods.iter().filter(|(s, _, _, _)| *s == stat).fold(total, |acc, (_, a, _, _)| combine(acc, *a));
    if let Some(action_index) = rs.attach {
        if let ActionDef::Attach { stat: s, bonus, rules, .. } = &rs.actions[action_index] {
            if *s == stat && (owner_turn || !rules.owner_turn_only) {
                // each attached card adds the action's bonus, or its own (a format's resource variant)
                total = inst.attached.iter().fold(total, |acc, a| combine(acc, cards[a.def].attach_bonus.unwrap_or(*bonus)));
            }
        }
    }
    total
}

/// The value of a stat on a card that cannot be affected by continuous effects (a card in hand, or the
/// inputs of a continuous effect's own filter): base, bonuses and attachments, clamped to the minimum.
pub(crate) fn stat_of(rs: &Ruleset, cards: &[Arc<CardDef>], inst: &CardInst, stat: usize, owner_turn: bool) -> i64 {
    core_stat_unclamped(rs, cards, inst, stat, owner_turn).max(rs.stat_mins[stat])
}

/// A read-only view of a game position: everything needed to evaluate a stat, a flag, a condition or a
/// filter, including continuous effects (which are computed here from the position and never stored).
/// A state builds one with [`State::ctx`]; the save loader builds one before the state exists.
///
/// A `Ctx` borrows the position, so the position cannot change while it lives: that makes it the natural
/// place to cache continuous-effect results (the continuous effects whose conditions hold, and the bonus
/// each unit gets from them). The cache is dropped with the `Ctx`, so any change to the state invalidates it
/// (the next `Ctx` starts empty). `stat_uncached` computes the same value the slow way; a test compares them.
pub(crate) struct Ctx<'a> {
    pub game: &'a Game,
    pub players: &'a [PlayerState],
    pub alive: &'a [bool],
    pub active: usize,
    /// The current turn number (0 when the view was built without it).
    pub turn: u32,
    /// The continuous effects whose conditions hold now, built on first use.
    active_effects: std::cell::OnceCell<Vec<ActiveEffect<'a>>>,
    /// The first layer, available while evaluating conditions that read its changes.
    first_layer: std::cell::OnceCell<Vec<ActiveEffect<'a>>>,
    iteration_effects: std::cell::RefCell<Vec<ActiveEffect<'a>>>,
    continuous_outputs: std::cell::RefCell<std::collections::HashMap<(Handle, usize), ContinuousOutput>>,
    /// Continuous bonus per (viewer, unit handle, stat).
    bonus_memo: std::cell::RefCell<std::collections::HashMap<(Option<usize>, u32, usize), i64, std::hash::BuildHasherDefault<SmallKeyHasher>>>,
    /// True while the conditions of continuous effects are being evaluated: filters then read base values
    /// (no continuous effects), so a condition can never depend on the effects it switches on.
    base_mode: std::cell::Cell<bool>,
    /// True while `active_effects` is being built (the guard against re-entering it).
    pub(crate) building: std::cell::Cell<bool>,
    /// The continuous negations that hold now, built on first use (see `negators`).
    negators: std::cell::OnceCell<Vec<(usize, &'a CardInst, &'a Continuous)>>,
    /// The cards the "up to N" bonus under way has already picked (not offered again).
    pub picked: &'a [Handle],
    /// The number the effect being resolved remembers (amount `number`), if any.
    pub number: Option<i64>,
    /// How many turns each seat has started (empty when the view was built without them).
    pub turns: &'a [u32],
    /// The card the effect being resolved remembers ("that card"), for filters that test against it.
    pub chosen: Option<Handle>,
    /// Set if the re-entry guard ever fired (it returns "no continuous effects" instead of recursing).
    guard_hit: std::cell::Cell<bool>,
}

/// A fast multiplicative hasher for the small integer keys of the continuous-effect memo (the default hasher
/// is built to resist attacks, which a memo of three small numbers does not need).
#[derive(Default)]
pub(crate) struct SmallKeyHasher(u64);

impl std::hash::Hasher for SmallKeyHasher {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(*b as u64);
        }
    }
    fn write_u8(&mut self, x: u8) {
        self.write_u64(x as u64);
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64);
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
    fn write_isize(&mut self, x: isize) {
        self.write_u64(x as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A continuous effect that holds in the position being read: its source and who controls it.
#[derive(Clone, Copy)]
pub(crate) struct ActiveEffect<'a> {
    controller: usize,
    /// The unit zone the source sits in.
    zone: usize,
    src: &'a CardInst,
    c: &'a Continuous,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ContinuousOutput {
    targets: Vec<Handle>,
    amount: Option<i64>,
    base: Option<i64>,
}

fn continuous_key(source: Handle, effect: &Continuous) -> (Handle, usize) {
    (source, std::ptr::from_ref(effect) as usize)
}

impl<'a> Ctx<'a> {
    pub fn new(game: &'a Game, players: &'a [PlayerState], alive: &'a [bool], active: usize) -> Ctx<'a> {
        Ctx {
            game,
            players,
            alive,
            active,
            turn: 0,
            active_effects: std::cell::OnceCell::new(),
            first_layer: std::cell::OnceCell::new(),
            iteration_effects: Default::default(),
            continuous_outputs: Default::default(),
            bonus_memo: Default::default(),
            base_mode: Default::default(),
            building: Default::default(),
            negators: std::cell::OnceCell::new(),
            guard_hit: Default::default(),
            picked: &[],
            number: None,
            turns: &[],
            chosen: None,
        }
    }

    /// A fresh view of the same position (no cached values) that reads the amount `number` as `number`.
    pub(crate) fn clone_with_number(&self, number: Option<i64>) -> Ctx<'a> {
        Ctx::new(self.game, self.players, self.alive, self.active).at_turn(self.turn).with_picked(self.picked).with_number(number).with_turns(self.turns).with_chosen(self.chosen)
    }
    /// The same view, knowing the card the effect being resolved remembers ("that card").
    pub fn with_chosen(mut self, chosen: Option<Handle>) -> Ctx<'a> {
        self.chosen = chosen;
        self
    }
    /// A new view of the same position with the same inputs (turn, picked cards, turn counts) but an empty cache.
    pub(crate) fn fresh(&self) -> Ctx<'a> {
        let mut ctx = Ctx::new(self.game, self.players, self.alive, self.active).at_turn(self.turn).with_picked(self.picked).with_turns(self.turns);
        ctx.number = self.number;
        ctx.chosen = self.chosen;
        ctx
    }
    /// The same view, reading the amount `number` as the number an effect remembers.
    pub fn with_number(mut self, number: Option<i64>) -> Ctx<'a> {
        self.number = number;
        self
    }
    /// The same view, knowing the cards an "up to N" bonus under way has picked.
    /// The same view, knowing how many turns each seat has started.
    pub fn with_turns(mut self, turns: &'a [u32]) -> Ctx<'a> {
        self.turns = turns;
        self
    }
    pub fn with_picked(mut self, picked: &'a [Handle]) -> Ctx<'a> {
        self.picked = picked;
        self
    }

    /// The same view, knowing the current turn number (lasting durations are fixed as turn numbers).
    pub fn at_turn(mut self, turn: u32) -> Ctx<'a> {
        self.turn = turn;
        self
    }

    /// The turn number at whose `expire-bonuses` step an effect lasting `duration` ends (for the lasting durations), given by
    /// `controller` to a card of `owner`. "Next turn" is the first turn of that seat after the current one, in seat order.
    /// The number of the first turn of `seat` after the current one (in seat order).
    ///
    /// Extra turns that the active seat has already been given come first and belong to that seat: the first turn of any OTHER seat
    /// after them counts them in, so an effect lasting through that seat's next turn is not used up by the active seat's extra turns.
    /// (The active seat's own "next turn" is unchanged: provisional reading Q84.)
    pub(crate) fn next_turn_of(&self, seat: usize) -> u32 {
        let pending = if seat == self.active { 0 } else { self.players.get(self.active).map_or(0, |ps| ps.extra_turns) };
        let mut s = self.active;
        for k in 1..=(2 * self.n() as u32) {
            s = self.next_alive(s);
            if s == seat {
                return self.turn.saturating_add(pending).saturating_add(k);
            }
        }
        self.turn.saturating_add(1)
    }

    /// Whose turn the turn numbered `turn` will be (a later turn than the current one), counting the active seat's pending extra turns.
    /// `None` when it is too far away to matter.
    pub(crate) fn seat_of_future_turn(&self, turn: u32) -> Option<usize> {
        let pending = self.players.get(self.active).map_or(0, |ps| ps.extra_turns);
        let ahead = turn.checked_sub(self.turn.saturating_add(pending))?;
        if ahead == 0 {
            return Some(self.active);
        }
        if ahead > 64 {
            return None;
        }
        let mut s = self.active;
        for _ in 0..ahead {
            s = self.next_alive(s);
        }
        Some(s)
    }

    pub(crate) fn expiry_turn(&self, duration: BonusDuration, controller: usize, owner: usize) -> u32 {
        let next_turn_of = |seat: usize| -> u32 { self.next_turn_of(seat) };
        match duration {
            BonusDuration::EndOfTurn | BonusDuration::EndOfBattle => self.turn.saturating_add(1),
            BonusDuration::UntilYourNextTurn => next_turn_of(controller),
            BonusDuration::EndOfYourNextTurn => next_turn_of(controller).saturating_add(1),
            BonusDuration::EndOfOpponentNextTurn => {
                let opp = self.opponents(controller).first().copied().unwrap_or(controller);
                next_turn_of(opp).saturating_add(1)
            }
            BonusDuration::OwnerNextRefresh => next_turn_of(owner).saturating_add(1),
            BonusDuration::WhileOnField => UNTIL_LEFT,
            BonusDuration::EndPhase => join_deadline(self.turn, true),
            BonusDuration::EndPhaseOfYourNextTurn => join_deadline(next_turn_of(controller), true),
            BonusDuration::EndPhaseOfOpponentTurn => {
                let opponent = self.opponents(controller).first().copied().unwrap_or(controller);
                let turn = if opponent == self.active { self.turn } else { next_turn_of(opponent) };
                join_deadline(turn, true)
            }
        }
    }

    /// Would granting `flag` for `duration` (by `controller`) add nothing to the card? True when the flag is printed on it, or a
    /// grant it already has lasts at least as long. Flags from continuous effects do not count (they may end sooner).
    /// May a `grant-flag` give its flags to a card in zone `z`? Units; a skip-refresh status also a resource card of the attach pool
    /// (a Stage is a unit).
    pub(crate) fn grant_zone_ok(&self, z: usize, flag: usize, also: &[usize]) -> bool {
        if self.is_unit_zone(z) {
            return true;
        }
        let rs = &self.game.ruleset;
        let pool = rs.attach.and_then(|i| if let ActionDef::Attach { pool, .. } = &rs.actions[i] { Some(*pool) } else { None });
        Some(z) == pool && std::iter::once(flag).chain(also.iter().copied()).all(|fi| rs.flags[fi].meaning == FlagMeaning::SkipRefresh)
    }

    pub(crate) fn grant_adds_nothing(&self, owner: usize, inst: &CardInst, flag: usize, duration: BonusDuration, controller: usize) -> bool {
        if self.game.cards[inst.def].flags.contains(&flag) {
            return true;
        }
        let lasting = |until: u32| inst.lasting_grants.iter().any(|(f, u, _)| *f == flag && deadline_order(*u) >= deadline_order(until));
        match duration {
            BonusDuration::EndOfBattle => inst.grants.iter().any(|(f, _)| *f == flag) || lasting(0),
            BonusDuration::EndOfTurn => inst.grants.iter().any(|(f, b)| *f == flag && !*b) || lasting(self.turn.saturating_add(1)),
            BonusDuration::EndPhase => inst.grants.iter().any(|(f, b)| *f == flag && !*b) || lasting(self.expiry_turn(duration, controller, owner)),
            d => lasting(self.expiry_turn(d, controller, owner)),
        }
    }

    fn n(&self) -> usize {
        self.players.len()
    }
    pub fn next_alive(&self, p: usize) -> usize {
        let n = self.n();
        (1..=n).map(|i| (p + i) % n).find(|&q| self.alive[q]).unwrap_or(p)
    }
    pub fn each_player(&self, p: usize) -> Vec<usize> {
        let n = self.n();
        (0..n).map(|i| (p + i) % n).filter(|&q| self.alive[q]).collect()
    }
    pub fn opponents(&self, p: usize) -> Vec<usize> {
        let n = self.n();
        let mut out: Vec<usize> = (1..n).map(|i| (p + i) % n).filter(|&q| self.alive[q]).collect();
        if self.game.ruleset.opponents == OpponentRule::NextSeat {
            out.truncate(1);
        }
        out
    }
    pub fn who_players(&self, who: Who, player: usize) -> Vec<usize> {
        match who {
            Who::SelfPlayer => vec![player],
            Who::Opponent => self.opponents(player),
            Who::EachPlayer => self.each_player(player),
            Who::NextPlayer => vec![self.next_alive(player)],
        }
    }
    /// The zones whose cards are units: the board, the leader zone and the stage (if the ruleset has them).
    pub fn unit_zones(&self) -> impl Iterator<Item = usize> + use<> {
        let r = self.game.ruleset.roles;
        std::iter::once(r.board).chain(r.primary_unit).chain(r.support_zone)
    }
    pub fn is_unit_zone(&self, zone: usize) -> bool {
        let r = self.game.ruleset.roles;
        zone == r.board || Some(zone) == r.primary_unit || Some(zone) == r.support_zone
    }
    /// The unit zones whose cards fight (attack, carry attached cards): the board and the leader zone, not the stage.
    pub fn fighter_zones(&self) -> impl Iterator<Item = usize> + use<> {
        let r = self.game.ruleset.roles;
        std::iter::once(r.board).chain(r.primary_unit)
    }
    pub fn find(&self, h: Handle) -> Option<(usize, usize, usize)> {
        for (p, ps) in self.players.iter().enumerate() {
            for (z, zone) in ps.zones.iter().enumerate() {
                if let Some(i) = zone.iter().position(|c| c.handle == h) {
                    return Some((p, z, i));
                }
            }
        }
        None
    }

    pub(crate) fn side_ok(&self, controller: usize, owner: usize, side: Side) -> bool {
        match side {
            Side::SelfSide => owner == controller,
            Side::Opponent => self.opponents(controller).contains(&owner),
            Side::Any => self.alive[owner] || owner == controller,
        }
    }

    /// Does the target part of a continuous effect of `src` (controlled by `controller`) reach the card `inst`
    /// that sits in `zone` of `owner`? Its filter looks at values without continuous effects, so this cannot
    /// recurse. The effect's own conditions are not checked here.
    fn target_reached(&self, controller: usize, src: &CardInst, c: &Continuous, owner: usize, zone: usize, inst: &CardInst) -> bool {
        if self.game.ruleset.fixed_point_conditions {
            return self.continuous_outputs.borrow().get(&continuous_key(src.handle, c)).is_some_and(|out| out.targets.contains(&inst.handle));
        }
        self.test_continuous_target(controller, src, c, owner, zone, inst, true)
    }

    fn test_continuous_target(&self, controller: usize, src: &CardInst, c: &Continuous, owner: usize, zone: usize, inst: &CardInst, core: bool) -> bool {
        match &c.to {
            ContTarget::SelfCard => src.handle == inst.handle,
            ContTarget::Others(f) => !(f.exclude_source && src.handle == inst.handle) && f.has_zone(zone) && self.side_ok(controller, owner, f.side) && self.matches_with(owner, zone, inst, f, core),
        }
    }

    /// The continuous effects whose conditions hold, in the order the scan has always used (seats, unit
    /// zones, cards, effects).
    pub(crate) fn active_effects(&self) -> &[ActiveEffect<'a>] {
        if self.building.get() {
            if let Some(effects) = self.first_layer.get() {
                return effects;
            }
            // Hard guard: nothing may ask for the active effects while they are being worked out. The
            // answer is "none" and the event is flagged, so no pack can recurse without end.
            self.guard_hit.set(true);
            return &[];
        }
        self.active_effects.get_or_init(|| {
            let mut out = Vec::new();
            if !self.game.any_continuous {
                return out;
            }
            if self.game.ruleset.fixed_point_conditions {
                return self.settle_continuous_effects();
            }
            self.building.set(true);
            self.base_mode.set(true);
            let mut later = Vec::new();
            for (p, ps) in self.players.iter().enumerate() {
                if !self.alive[p] {
                    continue;
                }
                let hand = self.game.ruleset.roles.hand;
                let hand_zone = self.game.any_hand_continuous.then_some(hand);
                for uz in self.unit_zones().chain(hand_zone) {
                    for src in &ps.zones[uz] {
                        if uz != hand && self.negated(src) {
                            crate::cov::hit("negated-continuous");
                            continue;
                        }
                        for (ci, c) in self.game.cards[src.def].continuous.iter().enumerate() {
                            if c.in_hand != (uz == hand) {
                                continue;
                            }
                            let effect = ActiveEffect { controller: p, zone: uz, src, c };
                            if c.after_continuous {
                                later.push((effect, ci));
                            } else if self.continuous_holds(&effect, ci) {
                                out.push(effect);
                            }
                        }
                    }
                }
            }
            self.base_mode.set(false);
            if !later.is_empty() {
                let _ = self.first_layer.set(out.clone());
                out.extend(later.into_iter().filter_map(|(effect, ci)| self.continuous_holds(&effect, ci).then_some(effect)));
                self.bonus_memo.borrow_mut().clear();
            }
            self.building.set(false);
            out
        })
    }

    fn with_active_effects<T>(&self, read: impl FnOnce(&[ActiveEffect<'a>]) -> T) -> T {
        if self.building.get() && self.game.ruleset.fixed_point_conditions {
            read(&self.iteration_effects.borrow())
        } else {
            read(self.active_effects())
        }
    }

    fn settle_continuous_effects(&self) -> Vec<ActiveEffect<'a>> {
        let hand = self.game.ruleset.roles.hand;
        let mut field_effects = Vec::new();
        let mut hand_effects = Vec::new();
        self.building.set(true);
        for player in self.each_player(self.active) {
            if !self.alive[player] {
                continue;
            }
            for zone in self.unit_zones().chain(self.game.any_hand_continuous.then_some(hand)) {
                for src in &self.players[player].zones[zone] {
                    for (index, continuous) in self.game.cards[src.def].continuous.iter().enumerate() {
                        if continuous.in_hand == (zone == hand) {
                            let effect = ActiveEffect { controller: player, zone, src, c: continuous };
                            let entries = if zone == hand { &mut hand_effects } else { &mut field_effects };
                            entries.push((effect, index));
                        }
                    }
                }
            }
        }

        let negating: Vec<_> = field_effects.iter().map(|(effect, _)| *effect)
            .filter(|effect| effect.c.negate == Some(Negate::All) && !self.negated_by_status(effect.src)).collect();
        let mut resolved = vec![None; field_effects.len()];
        let mut seen = Vec::new();
        let pass_limit = field_effects.len().saturating_mul(2).clamp(16, 256);
        for pass in 0..=pass_limit {
            let before = resolved.clone();
            let cycles = self.cyclic_negations(&negating);
            for (slot, (effect, index)) in field_effects.iter().enumerate() {
                let output = if !self.negated_by_status(effect.src)
                    && (!self.negated_by_rule(effect.src) || cycles.contains(&continuous_key(effect.src.handle, effect.c)))
                    && self.continuous_holds(effect, *index)
                {
                    Some(self.evaluate_continuous(*effect))
                } else {
                    None
                };
                if output != resolved[slot] {
                    self.publish_continuous(*effect, output.clone());
                    resolved[slot] = output;
                    *self.iteration_effects.borrow_mut() = field_effects.iter().zip(&resolved)
                        .filter_map(|((effect, _), out)| out.is_some().then_some(*effect)).collect();
                }
            }
            if resolved == before {
                break;
            }
            if seen.contains(&resolved) || pass == pass_limit {
                crate::cov::hit("continuous-conditions-cycle");
                let fallback = &seen[0];
                for ((effect, _), output) in field_effects.iter().zip(fallback) {
                    self.publish_continuous(*effect, output.clone());
                }
                *self.iteration_effects.borrow_mut() = field_effects.iter().zip(fallback)
                    .filter_map(|((effect, _), out)| out.is_some().then_some(*effect)).collect();
                break;
            }
            seen.push(resolved.clone());
        }
        if self.game.any_negate && self.players.iter().enumerate().any(|(owner, player)| self.alive[owner]
            && self.unit_zones().any(|zone| player.zones[zone].iter().any(|unit| self.negated(unit))))
        {
            crate::cov::hit("negated-continuous");
        }
        let hand = hand_effects.into_iter().filter(|(effect, index)| self.continuous_holds(effect, *index))
            .map(|(effect, _)| (effect, self.evaluate_continuous(effect))).collect::<Vec<_>>();
        let mut out = self.iteration_effects.take();
        for (effect, output) in hand {
            self.publish_continuous(effect, Some(output));
            out.push(effect);
        }
        self.building.set(false);
        out
    }

    fn evaluate_continuous(&self, effect: ActiveEffect<'a>) -> ContinuousOutput {
        let ActiveEffect { controller, src, c, .. } = effect;
        let targets = match &c.to {
            ContTarget::SelfCard => vec![src.handle],
            ContTarget::Others(filter) => {
                let mut targets = Vec::new();
                for (owner, player) in self.players.iter().enumerate().filter(|(owner, _)| self.side_ok(controller, *owner, filter.side)) {
                    for zone in filter.zones() {
                        targets.extend(player.zones[zone].iter().filter(|inst| self.test_continuous_target(controller, src, c, owner, zone, inst, false)).map(|inst| inst.handle));
                    }
                }
                targets
            }
        };
        let amount = c.stat.map(|(_, amount)| {
            c.scale.as_ref().map_or(amount, |scale| {
                crate::cov::hit("continuous-scaled");
                amount.saturating_mul(self.scale_times(controller, Some(src.handle), scale))
            })
        });
        let base = c.set_base.and_then(|(stat, base)| match base {
            BaseValue::Value(value) => Some(value),
            BaseValue::OwnPrimaryUnit => {
                let zone = self.game.ruleset.roles.primary_unit?;
                self.players[controller].zones[zone].first().map(|unit| self.base_value(controller, zone, unit, stat))
            }
        });
        ContinuousOutput { targets, amount, base }
    }

    fn publish_continuous(&self, effect: ActiveEffect<'a>, output: Option<ContinuousOutput>) {
        let key = continuous_key(effect.src.handle, effect.c);
        if let Some(output) = output {
            self.continuous_outputs.borrow_mut().insert(key, output);
        } else {
            self.continuous_outputs.borrow_mut().remove(&key);
        }
        self.bonus_memo.borrow_mut().clear();
    }

    fn cyclic_negations(&self, negating: &[ActiveEffect<'a>]) -> Vec<(Handle, usize)> {
        let edges: Vec<Vec<usize>> = negating.iter().map(|source| negating.iter().enumerate()
            .filter(|&(_, target)| self.test_continuous_target(source.controller, source.src, source.c, target.controller, target.zone, target.src, false))
            .map(|(index, _)| index).collect()).collect();
        negating.iter().enumerate().filter_map(|(index, effect)| {
            let mut pending = edges[index].clone();
            let mut visited = vec![false; edges.len()];
            while let Some(next) = pending.pop() {
                if next == index {
                    return Some(continuous_key(effect.src.handle, effect.c));
                }
                if !std::mem::replace(&mut visited[next], true) {
                    pending.extend(&edges[next]);
                }
            }
            None
        }).collect()
    }

    fn continuous_holds(&self, effect: &ActiveEffect<'_>, index: usize) -> bool {
        let holds = effect.c.conditions.iter().all(|c| self.cond_holds(effect.controller, Some(effect.src.handle), c));
        if holds {
            crate::coverage::record(&self.game.cards[effect.src.def].id, "continuous", index, "conditions-held");
        }
        holds
    }

    /// Are the card's own effects negated (rule 8-2)? Only a status given for a while does it (never a printed flag or a continuous
    /// effect), so this reads the card's grants alone and cannot recurse.
    pub(crate) fn negated(&self, inst: &CardInst) -> bool {
        if !self.game.any_negate {
            return false;
        }
        self.negated_by_status(inst) || (self.game.any_negate_rule && self.negated_by_rule(inst))
    }

    /// Is the card negated by a status given for a while (a grant of the flag meaning `effects-negated`)?
    fn negated_by_status(&self, inst: &CardInst) -> bool {
        let rs = &self.game.ruleset;
        inst.grants.iter().map(|(g, _)| *g).chain(inst.lasting_grants.iter().map(|(g, _, _)| *g)).any(|f| rs.flags[f].meaning == FlagMeaning::EffectsNegated)
    }

    /// The continuous negations that hold: `(controller, source card, effect)`. A source card negated by a status gives none; one
    /// negated by another card's continuous negation still does (open question 89), so this never recurses. A negation has no
    /// conditions (pack rule), so nothing else is read.
    fn negators(&self) -> &[(usize, &'a CardInst, &'a Continuous)] {
        self.negators.get_or_init(|| {
            let mut out = Vec::new();
            for (p, ps) in self.players.iter().enumerate() {
                if !self.alive[p] {
                    continue;
                }
                for uz in self.unit_zones() {
                    for src in &ps.zones[uz] {
                        if self.negated_by_status(src) {
                            continue;
                        }
                        for c in &self.game.cards[src.def].continuous {
                            if c.negate.is_some() {
                                out.push((p, src, c));
                            }
                        }
                    }
                }
            }
            out
        })
    }

    /// Is the unit negated by a continuous negation of all the effects of the units it reaches (rule 8-2)?
    fn negated_by_rule(&self, inst: &CardInst) -> bool {
        if self.game.ruleset.fixed_point_conditions {
            return self.with_active_effects(|effects| effects.iter().any(|effect| effect.c.negate == Some(Negate::All)
                && self.continuous_outputs.borrow().get(&continuous_key(effect.src.handle, effect.c)).is_some_and(|out| out.targets.contains(&inst.handle))));
        }
        let Some((owner, zone, _)) = self.find(inst.handle) else { return false };
        self.is_unit_zone(zone) && self.negators().iter().any(|(controller, src, c)| c.negate == Some(Negate::All) && self.target_reached(*controller, src, c, owner, zone, inst))
    }

    /// Are the effects with trigger `trigger` of the cards of `owner` negated (a continuous `Negate::Triggers` of theirs, or a player
    /// rule on them; rule 8-2-1-1: such an effect does not activate)?
    pub(crate) fn trigger_negated(&self, owner: usize, trigger: Trigger) -> bool {
        if !self.game.any_negate_rule {
            return false;
        }
        let permanent = if self.game.ruleset.fixed_point_conditions {
            self.with_active_effects(|effects| effects.iter().any(|e| e.controller == owner && matches!(&e.c.negate, Some(Negate::Triggers(t)) if t.contains(&trigger))))
        } else {
            self.negators().iter().any(|(controller, _, c)| *controller == owner && matches!(&c.negate, Some(Negate::Triggers(t)) if t.contains(&trigger)))
        };
        permanent
            || self.players[owner].rules.iter().any(|r| matches!(r.rule(self.game), PlayerRule::NegateTriggers(t) if t.contains(&trigger)))
    }

    /// Like `trigger_negated`, for the effects of card `def`. A one-shot card (a kind played to a zone that is not a unit zone, an
    /// Event) does not enter play: its primary effect is an activation, so a negation of the entry trigger `on-play` does not stop it
    /// (rule 10-2-3: [Main] is a keyword of its own, and "your [On Play] effects are negated" names a different one).
    pub(crate) fn trigger_negated_for(&self, owner: usize, trigger: Trigger, def: usize) -> bool {
        if trigger == Trigger::OnPlay {
            let game = &self.game;
            if !self.is_unit_zone(game.ruleset.kinds[game.cards[def].kind].play_to) {
                return false;
            }
        }
        self.trigger_negated(owner, trigger)
    }

    /// Is the unit protected (flag `meaning`) against the card `other` (lying at `(oo, oz)`) by a continuous effect that holds only
    /// against some cards (`Continuous::vs`; rules 1-3-3, 10-2-1-3)?
    pub(crate) fn protected_vs(&self, owner: usize, zone: usize, inst: &CardInst, meaning: FlagMeaning, other: Option<(usize, usize, &CardInst)>) -> bool {
        let Some((oo, oz, oc)) = other else { return false };
        let rs = &self.game.ruleset;
        self.active_effects().iter().any(|e| {
            e.c.flag.is_some_and(|f| rs.flags[f].meaning == meaning)
                && e.c.vs.as_ref().is_some_and(|vs| self.side_ok(owner, oo, vs.side) && vs.kind_ok(self.game.cards[oc.def].kind) && self.matches_with_any_zone(oo, oz, oc, vs))
                && self.target_reached(e.controller, e.src, e.c, owner, zone, inst)
        })
    }

    /// Did the re-entry guard of `active_effects` ever fire for this view?
    #[allow(dead_code)]
    pub(crate) fn guard_hit(&self) -> bool {
        self.guard_hit.get()
    }

    /// May `viewer` (if any) see the unit zone `zone` of seat `p`?
    fn zone_seen(&self, viewer: Option<usize>, zone: usize, p: usize) -> bool {
        match viewer {
            None => true,
            Some(v) => match self.game.ruleset.zones[zone].visibility {
                Visibility::Public => true,
                Visibility::Owner => p == v,
                Visibility::Hidden => false,
            },
        }
    }

    /// Total of the continuous stat bonuses that reach a unit. With `viewer` only the bonuses of source
    /// cards that seat may see (in zones it can see) count, so a value shown to it never reveals a hidden card.
    fn continuous_stat(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        // Most positions have no continuous effect aimed at this stat: nothing to add, nothing to remember.
        if self.base_mode.get() || !self.with_active_effects(|effects| effects.iter().any(|e| e.c.stat.is_some_and(|(s, _)| s == stat))) {
            return 0;
        }
        let key = (viewer, inst.handle.0, stat);
        if let Some(v) = self.bonus_memo.borrow().get(&key) {
            return *v;
        }
        let total = self.with_active_effects(|effects| {
            let mut total: i64 = 0;
            for e in effects {
                if let Some((s, amount)) = e.c.stat {
                    if s == stat && self.zone_seen(viewer, e.zone, e.controller) && self.target_reached(e.controller, e.src, e.c, owner, zone, inst) {
                        let amount = self.cont_amount(e.controller, e.src, e.c, amount);
                        total = if self.game.ruleset.stat_highest[stat] { total.max(amount) } else { total.saturating_add(amount) };
                    }
                }
            }
            total
        });
        self.bonus_memo.borrow_mut().insert(key, total);
        total
    }

    /// The same value as `continuous_stat`, computed from scratch with no cache (the reference the cache is tested against).
    #[cfg(test)]
    fn continuous_stat_uncached(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        let mut total: i64 = 0;
        for (p, ps) in self.players.iter().enumerate() {
            if !self.alive[p] {
                continue;
            }
            let hand = self.game.ruleset.roles.hand;
            for uz in self.unit_zones().chain(std::iter::once(hand)) {
                if !self.zone_seen(viewer, uz, p) {
                    continue;
                }
                for src in &ps.zones[uz] {
                    for c in &self.game.cards[src.def].continuous {
                        if c.in_hand != (uz == hand) {
                            continue;
                        }
                        if let Some((s, amount)) = c.stat {
                            if s == stat && self.target_reached(p, src, c, owner, zone, inst) && c.conditions.iter().all(|cd| self.cond_holds(p, Some(src.handle), cd)) {
                                let amount = self.cont_amount(p, src, c, amount);
                                total = if self.game.ruleset.stat_highest[stat] { total.max(amount) } else { total.saturating_add(amount) };
                            }
                        }
                    }
                }
            }
        }
        total
    }

    /// The effective value of a stat on a card in `zone` of `owner`.
    pub fn stat(&self, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        self.stat_as_seen_by(None, owner, zone, inst, stat)
    }

    /// The effective value of a stat as `viewer` may know it: continuous bonuses from cards it cannot see
    /// are left out. `None` is the true value.
    pub fn stat_as_seen_by(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        let rs = &self.game.ruleset;
        if let Some(value) = inst.fixed_value(stat) {
            return value.max(rs.stat_mins[stat]);
        }
        let mut total = core_stat_unclamped(rs, &self.game.cards, inst, stat, owner == self.active);
        let bonus = self.continuous_stat(viewer, owner, zone, inst, stat);
        if rs.stat_highest[stat] {
            let setting = self.continuous_base(viewer, owner, zone, inst, stat).unwrap_or(i64::MIN);
            return total.max(bonus).max(setting).max(rs.stat_mins[stat]);
        }
        total = total.saturating_add(bonus);
        // a base value a continuous effect sets (rule 4-9-2-1: the highest of the effects that set it)
        if let Some(b) = self.continuous_base(viewer, owner, zone, inst, stat) {
            total = total.saturating_add(b.saturating_sub(inst.base(&self.game.cards, stat)));
        }
        total.max(rs.stat_mins[stat])
    }

    /// The base value of a stat a continuous effect gives the card, combined with the ones effects of the turn set (the highest
    /// applies, rule 4-9-2-1); `None` when no continuous effect sets it. Never read while continuous effects are worked out.
    fn continuous_base(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> Option<i64> {
        if self.base_mode.get() || !self.game.any_set_base {
            return None;
        }
        let best = self.with_active_effects(|effects| {
            let mut best: Option<i64> = None;
            for e in effects {
                let Some((s, v)) = e.c.set_base else { continue };
                if s != stat || !self.zone_seen(viewer, e.zone, e.controller) || !self.target_reached(e.controller, e.src, e.c, owner, zone, inst) {
                    continue;
                }
                let v = if self.game.ruleset.fixed_point_conditions {
                    let Some(value) = self.continuous_outputs.borrow().get(&continuous_key(e.src.handle, e.c)).and_then(|out| out.base) else { continue };
                    value
                } else { match v {
                    BaseValue::Value(v) => v,
                    BaseValue::OwnPrimaryUnit => {
                        let Some(lz) = self.game.ruleset.roles.primary_unit else { continue };
                        let Some(l) = self.players[e.controller].zones[lz].first() else { continue };
                        l.base(&self.game.cards, stat)
                    }
                } };
                crate::cov::hit("continuous-set-base");
                best = Some(best.map_or(v, |b| b.max(v)));
            }
            best
        });
        let own = inst.base_sets.iter().filter(|set| set.stat == stat && !set.fixed).map(|set| set.value).max();
        best.map(|b| own.map_or(b, |o| o.max(b)))
    }

    /// The base value of a stat on a card in play: printed, or set by an effect (one-shot or continuous, rule 4-9-2-1).
    pub(crate) fn base_value(&self, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        self.continuous_base(None, owner, zone, inst, stat).unwrap_or_else(|| inst.base(&self.game.cards, stat))
    }

    /// `has_flag` by scanning every unit, with no cache.
    #[cfg(test)]
    pub fn has_flag_uncached(&self, owner: usize, zone: usize, inst: &CardInst, meaning: FlagMeaning) -> bool {
        let rs = &self.game.ruleset;
        if (!self.negated(inst) && self.game.cards[inst.def].flags.iter().any(|&f| rs.flags[f].meaning == meaning)) || inst.granted_flags().any(|f| rs.flags[f].meaning == meaning) {
            return true;
        }
        if !self.is_unit_zone(zone) {
            return false;
        }
        for (p, ps) in self.players.iter().enumerate() {
            if !self.alive[p] {
                continue;
            }
            for uz in self.unit_zones() {
                for src in &ps.zones[uz] {
                    if self.negated(src) {
                        continue;
                    }
                    for c in &self.game.cards[src.def].continuous {
                        if c.flag.is_some_and(|f| rs.flags[f].meaning == meaning)
                            && c.vs.is_none()
                            && self.target_reached(p, src, c, owner, zone, inst)
                            && c.conditions.iter().all(|cd| self.cond_holds(p, Some(src.handle), cd))
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    /// `stat_as_seen_by` without the cache.
    #[cfg(test)]
    pub fn stat_uncached(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, stat: usize) -> i64 {
        let rs = &self.game.ruleset;
        if let Some(value) = inst.fixed_value(stat) {
            return value.max(rs.stat_mins[stat]);
        }
        let mut total = core_stat_unclamped(rs, &self.game.cards, inst, stat, owner == self.active);
        let bonus = self.continuous_stat_uncached(viewer, owner, zone, inst, stat);
        total = if rs.stat_highest[stat] { total.max(bonus) } else { total.saturating_add(bonus) };
        total.max(rs.stat_mins[stat])
    }

    /// Does the unit have this particular keyword flag (printed on the card, granted for a while, or given
    /// by a continuous effect whose source `viewer` may see; `None` sees everything)?
    pub fn flag_on(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst, fi: usize) -> bool {
        if (self.game.cards[inst.def].flags.contains(&fi) && !self.negated(inst)) || inst.granted(fi) {
            return true;
        }
        if !self.game.any_continuous_flag || !self.is_unit_zone(zone) {
            return false;
        }
        self.with_active_effects(|effects| effects.iter().any(|e| e.c.flag == Some(fi) && e.c.vs.is_none() && self.zone_seen(viewer, e.zone, e.controller) && self.target_reached(e.controller, e.src, e.c, owner, zone, inst)))
    }

    /// How many hand cards an attack of this unit costs: the amounts of the `attack-cost-discard` statuses it was given (open question 99).
    fn legacy_attack_discard(&self, inst: &CardInst) -> u32 {
        if !self.game.any_attack_cost {
            return 0;
        }
        let rs = &self.game.ruleset;
        inst.grants.iter().map(|(g, _)| *g).chain(inst.lasting_grants.iter().map(|(g, _, _)| *g)).filter(|f| rs.flags[*f].meaning == FlagMeaning::AttackCost).filter_map(|f| rs.flags[f].amount).sum()
    }

    fn typed_attack_flags(&self, inst: &CardInst) -> Vec<usize> {
        let printed = self.game.cards[inst.def].flags.iter().copied().filter(|_| !self.negated(inst));
        let granted = inst.grants.iter().map(|(flag, _)| *flag).chain(inst.lasting_grants.iter().map(|(flag, _, _)| *flag));
        printed.chain(granted).filter(|&flag| self.game.ruleset.flags[flag].attack_cost.is_some()).collect()
    }

    /// Does the unit have a flag with this meaning (from its card, a temporary grant or a continuous effect)?
    pub fn has_flag(&self, owner: usize, zone: usize, inst: &CardInst, meaning: FlagMeaning) -> bool {
        let rs = &self.game.ruleset;
        rs.flags.iter().enumerate().any(|(fi, f)| f.meaning == meaning && self.flag_on(None, owner, zone, inst, fi))
    }

    /// The names of every keyword flag the unit has, as `viewer` may know them.
    pub fn flag_names(&self, viewer: Option<usize>, owner: usize, zone: usize, inst: &CardInst) -> Vec<String> {
        let rs = &self.game.ruleset;
        (0..rs.flags.len()).filter(|&fi| self.flag_on(viewer, owner, zone, inst, fi)).map(|fi| rs.flags[fi].name.clone()).collect()
    }

    /// The card-level parts of a filter (kind, words, flags, stat comparisons). The side and zone parts are
    /// applied by the caller; `zone` is where the card lies. With `core` the stat and flag tests ignore
    /// continuous effects.
    fn matches_with(&self, owner: usize, zone: usize, inst: &CardInst, f: &Filter, core: bool) -> bool {
        let core = core || self.base_mode.get();
        let rs = &self.game.ruleset;
        let cards = &self.game.cards;
        let def = &cards[inst.def];
        let base = |stat| if core || f.base_stats.is_empty() { inst.base(cards, stat) } else { self.base_value(owner, zone, inst, stat) };
        let has_trigger = |trigger| {
            def.effects.iter().any(|effect| effect.trigger == trigger)
                && (!self.is_unit_zone(zone) || !(self.negated_by_status(inst) || (!core && self.negated(inst))))
        };
        if !f.kind_ok(def.kind) || !f.card_tests(rs, def, base, has_trigger) {
            return false;
        }
        if f.rested.is_some_and(|r| inst.rested != r) {
            return false;
        }
        if f.face_up.is_some_and(|u| inst.face_up != u) {
            return false;
        }
        if f.attached.is_some_and(|a| inst.attached.is_empty() == a) {
            return false;
        }
        if f.attached_count.is_some_and(|(op, v)| !op.test(inst.attached.len() as i64, v)) {
            crate::cov::hit("filter-attached-count");
            return false;
        }
        if let Some(rel) = f.that_card {
            if !self.that_card_ok(inst, rel) {
                return false;
            }
        }
        if !f.attached_vs.is_empty() {
            crate::cov::hit("filter-attached-vs");
            let given = inst.attached.len() as i64;
            if !f.attached_vs.iter().all(|&(s, op)| {
                let value = if core { stat_of(rs, cards, inst, s, owner == self.active) } else { self.stat(owner, zone, inst, s) };
                op.test(value, given)
            }) {
                return false;
            }
        }
        if !f.traits.is_empty() {
            crate::cov::hit("filter-traits");
        }
        if !f.colors.is_empty() {
            crate::cov::hit("filter-colors");
        }
        if !f.names.is_empty() {
            crate::cov::hit("filter-names");
        }
        if !f.attributes.is_empty() {
            crate::cov::hit("filter-attributes");
        }
        if !f.flags.is_empty() {
            crate::cov::hit("filter-flags");
        }
        if !f.traits.test(|w| def.traits.iter().any(|t| t == w))
            || !f.colors.test(|w| def.colors.iter().any(|t| t == w))
            || !f.names_ok(def)
            || !f.attributes.test(|w| def.attributes.iter().any(|a| a == w) || self.attribute_granted(inst, w))
            || !f.contains_ok(def)
        {
            return false;
        }
        if !f.flags.is_empty() {
            let has = |fi: usize| if core { def.flags.contains(&fi) || inst.granted(fi) } else { self.flag_on(None, owner, zone, inst, fi) };
            if !f.flags.test(has) {
                return false;
            }
        }
        if !f.either.is_empty() && !f.either.iter().any(|a| a.has_zone(zone) && self.matches_with(owner, zone, inst, a, core)) {
            return false;
        }
        f.stats.iter().all(|&(s, op, v)| {
            let value = if core { stat_of(rs, cards, inst, s, owner == self.active) } else { self.stat(owner, zone, inst, s) };
            op.test(value, v)
        })
    }

    /// Has an effect given the card the attribute `w` for a while (a granted flag of meaning `attribute`)?
    fn attribute_granted(&self, inst: &CardInst, w: &str) -> bool {
        if inst.grants.is_empty() && inst.lasting_grants.is_empty() {
            return false;
        }
        let rs = &self.game.ruleset;
        inst.grants.iter().map(|(g, _)| *g).chain(inst.lasting_grants.iter().map(|(g, _, _)| *g)).any(|f| rs.flags[f].meaning == FlagMeaning::Attribute && rs.flags[f].attribute.as_deref() == Some(w))
    }

    /// Does the card relate to the card the effect remembers as `rel` says (printed names and colours)?
    fn that_card_ok(&self, inst: &CardInst, rel: ThatRel) -> bool {
        let that = self.chosen.and_then(|h| self.find(h)).map(|(o, z, i)| self.players[o].zones[z][i].def);
        let Some(td) = that else { return !rel.same_name && !rel.other_colors };
        crate::cov::hit("filter-that-card");
        let (a, b) = (&self.game.cards[inst.def], &self.game.cards[td]);
        if rel.not && Some(inst.handle) == self.chosen {
            return false;
        }
        if rel.same_name {
            let names = |c: &'a CardDef| std::iter::once(c.name.as_str()).chain(c.alt_names.iter().map(|x| x.as_str()));
            if !names(a).any(|n| names(b).any(|m| m == n)) {
                return false;
            }
        }
        if rel.other_colors && a.colors.iter().any(|c| b.colors.contains(c)) {
            return false;
        }
        true
    }

    /// Does the card (lying in `zone`, owned by `owner`) match the filter's card-level parts?
    pub fn matches(&self, owner: usize, zone: usize, inst: &CardInst, f: &Filter) -> bool {
        self.matches_with(owner, zone, inst, f, false)
    }

    /// The cards a filter matches for the controller `player`: `(owner, handle)`, sides in turn order, then
    /// the filter's zones, then zone order. With `targeting` a unit that cannot be targeted is left out when
    /// it belongs to someone else (effects pick cards; a condition only counts them).
    pub fn candidates(&self, player: usize, f: &Filter, targeting: bool) -> Vec<(usize, Handle)> {
        self.candidates_from(player, f, targeting, None)
    }

    /// `candidates`, for an effect whose own card is `source`: a filter with `exclude_source` leaves it out.
    pub fn candidates_from(&self, player: usize, f: &Filter, targeting: bool, source: Option<Handle>) -> Vec<(usize, Handle)> {
        let exclude = if f.exclude_source { source } else { None };
        if f.only_source && source.is_none() {
            return Vec::new();
        }
        // A stat compared with a count: the counts are read once, from the controller's point of view.
        let vs: Vec<(usize, Op, i64)> = f.stat_vs.iter().map(|(s, op, a)| (*s, *op, self.amount(player, source, a))).collect();
        let sides: Vec<usize> = match f.side {
            Side::SelfSide => vec![player],
            Side::Opponent => self.opponents(player),
            Side::Any => self.each_player(player),
        };
        let mut out = Vec::new();
        if !f.extra_zones.is_empty() {
            crate::cov::hit("filter-several-zones");
        }
        for o in sides {
            for z in f.zones() {
                for c in &self.players[o].zones[z] {
                    if exclude == Some(c.handle) || (f.only_source && source != Some(c.handle)) || !self.matches(o, z, c, f) {
                        continue;
                    }
                    if !vs.iter().all(|&(s, op, v)| {
                        let now = if self.base_mode.get() { stat_of(&self.game.ruleset, &self.game.cards, c, s, o == self.active) } else { self.stat(o, z, c, s) };
                        op.test(now, v)
                    }) {
                        continue;
                    }
                    if targeting && o != player && self.is_unit_zone(z) && self.has_flag(o, z, c, FlagMeaning::CannotBeTargeted) {
                        crate::cov::hit("status-cannot-be-targeted");
                        continue;
                    }
                    out.push((o, c.handle));
                }
            }
        }
        out
    }

    /// What it costs to play a card by effect: can the player pay `cost`, the way the first play action pays?
    pub fn play_affordable(&self, player: usize, cost: PlayCost) -> bool {
        match cost {
            PlayCost::Free => true,
            PlayCost::Pay(n) => {
                let rs = &self.game.ruleset;
                match rs.actions.iter().find_map(|a| if let ActionDef::Play { pay, .. } = a { Some(*pay) } else { None }) {
                    Some(pay) => can_pay(&self.players[player], pay, n),
                    None => false,
                }
            }
        }
    }

    /// The candidates of a selecting block: what its filter matches, subject to the block's restrictions.
    pub fn candidates_for(&self, player: usize, sel: &Selector, block: &Block, source: Option<Handle>) -> Vec<(usize, Handle)> {
        self.block_candidates(player, sel, block, source, false)
    }

    fn blocks_departure(&self, player: usize, owner: usize, zone: usize, inst: &CardInst, source: Option<Handle>, destroy: bool) -> bool {
        let opposing = owner != player && self.opponents(owner).contains(&player);
        if opposing && self.is_unit_zone(zone) && self.has_flag(owner, zone, inst, FlagMeaning::CannotLeaveByOpponentEffects) {
            crate::cov::hit("status-cannot-leave-by-opponent");
            return true;
        }
        if !destroy {
            return false;
        }
        let source = source.and_then(|handle| self.find(handle)).map(|(seat, area, index)| (seat, area, &self.players[seat].zones[area][index]));
        if self.has_flag(owner, zone, inst, FlagMeaning::CannotBeDestroyedByEffects) {
            crate::cov::hit("status-indestructible-by-effects");
            true
        } else if self.protected_vs(owner, zone, inst, FlagMeaning::CannotBeDestroyedByEffects, source) {
            crate::cov::hit("protected-vs-effect");
            true
        } else if opposing && self.has_flag(owner, zone, inst, FlagMeaning::CannotBeDestroyedByOpponentEffects) {
            crate::cov::hit("status-indestructible-by-opponent");
            true
        } else {
            false
        }
    }

    fn block_candidates(&self, player: usize, sel: &Selector, block: &Block, source: Option<Handle>, payment: bool) -> Vec<(usize, Handle)> {
        let mut c = self.candidates_from(player, &sel.filter, true, source);
        c.retain(|&(_, h)| {
            if !payment && deferred_pick(&self.game.ruleset, block, sel) && self.picked.contains(&h) {
                return false;
            }
            let Some((o, z, i)) = self.find(h) else { return false };
            let inst = &self.players[o].zones[z][i];
            let def = &self.game.cards[inst.def];
            // the effect's controller is an opponent of the card's owner (statuses against "your opponent's effects")
            let theirs = o != player && self.opponents(o).contains(&player);
            let unit = self.is_unit_zone(z);
            // "with a total power of N or less": the card's value now with the picks so far must stay within the total
            if let Some((stat, max)) = sel.pick.and_then(|k| k.total) {
                if self.stat(o, z, inst, stat).saturating_add(self.number.unwrap_or(0)) > max {
                    crate::cov::hit("pick-total-excluded");
                    return false;
                }
            }
            // "with different card names": a name an earlier pick of this selection has is not offered again
            if sel.pick.is_some_and(|k| k.distinct) && self.picked.iter().any(|&p| self.find(p).is_some_and(|(po, pz, pi)| {
                let picked = &self.game.cards[self.players[po].zones[pz][pi].def];
                if matches!(block, Block::Play { together: true, .. }) || matches!(block, Block::Play { .. }) && deferred_pick(&self.game.ruleset, block, sel) {
                    std::iter::once(&def.name).chain(&def.alt_names).any(|n| n == &picked.name || picked.alt_names.contains(n))
                } else {
                    def.name == picked.name
                }
            })) {
                crate::cov::hit("pick-distinct-names");
                return false;
            }
            // "your Leader and 1 Character": a kind an earlier pick of this selection is of is not offered again
            if sel.pick.is_some_and(|k| k.distinct_kinds) && self.picked.iter().any(|&p| self.find(p).is_some_and(|(po, pz, pi)| self.game.cards[self.players[po].zones[pz][pi].def].kind == def.kind)) {
                crate::cov::hit("pick-distinct-kinds");
                return false;
            }
            if (payment || !self.game.ruleset.select_protected) && matches!(block, Block::Remove { .. } | Block::Move { .. })
                && self.blocks_departure(player, o, z, inst, source, matches!(block, Block::Remove { .. }))
            {
                return false;
            }
            if let Block::Move { to, .. } = block {
                if self.buffer_to_hand_barred(player, o, z, *to) {
                    crate::cov::hit("player-rule-no-life-to-hand");
                    return false;
                }
            }
            if let (Block::SetRest { rested: false, .. }, Some(src)) = (block, source.and_then(|s| self.find(s))) {
                let pool = self.game.ruleset.attach.and_then(|i| if let ActionDef::Attach { pool, .. } = &self.game.ruleset.actions[i] { Some(*pool) } else { None });
                if Some(z) == pool && o == player && self.no_ready_resources(player, self.game.cards[self.players[src.0].zones[src.1][src.2].def].kind) {
                    crate::cov::hit("player-rule-no-ready-resources");
                    return false;
                }
            }
            match block {
                Block::SetRest { rested: true, .. } if unit && self.cannot_rest(o, z, inst, theirs) => {
                    crate::cov::hit("status-cannot-be-rested");
                    false
                }
                // rule 1-3-3: "cannot be rested by your opponent's Leader and Character effects" holds against those cards only
                Block::SetRest { rested: true, .. }
                    if unit && theirs && self.protected_vs(o, z, inst, FlagMeaning::CannotBeRestedByOpponentEffects, source.and_then(|s| self.find(s)).map(|(so, sz, si)| (so, sz, &self.players[so].zones[sz][si]))) =>
                {
                    crate::cov::hit("protected-vs-rest");
                    false
                }
                Block::SetRest { rested, .. } => self.game.ruleset.zones[z].restable && !self.picked.contains(&h) && (unit || inst.rested != *rested),
                Block::Play { together: true, .. } | Block::Move { order: true, private: true, .. } if self.picked.contains(&h) => false,
                Block::Invoke { main: Some(_) } => {
                    self.game.ruleset.kinds[def.kind].play_to == self.game.ruleset.roles.trash
                        && def.needs.is_empty()
                        && def.effects.iter().any(|e| e.trigger == Trigger::OnPlay)
                        && (z != self.game.ruleset.roles.hand || self.may_play(o, z, inst, Some(PlayCost::Free)))
                }
                Block::Give { rested_only, active_only, .. } => {
                    let rs = &self.game.ruleset;
                    match rs.attach.map(|i| &rs.actions[i]) {
                        // the unit is given cards of its owner's pool; a unit already picked by this selection is not offered again
                        Some(ActionDef::Attach { pool, max_per_unit, .. }) => {
                            !self.picked.contains(&h)
                                && (z == rs.roles.board || Some(z) == rs.roles.primary_unit)
                                && (inst.attached.len() as u64) < *max_per_unit as u64
                                && self.players[o].zones[*pool].iter().any(|c| (!*rested_only || c.rested) && (!*active_only || !c.rested))
                        }
                        _ => false,
                    }
                }
                // a bonus given to several picked cards one by one: a card already picked is not offered again
                Block::Bonus { .. } if self.picked.contains(&h) => false,
                Block::SetBase { copy: Some(CopyFrom::EachOther), .. } if self.picked.contains(&h) => false,
                Block::Select { keep: true, .. } if self.picked.contains(&h) => false,
                Block::Remove { .. } => {
                    !(sel.pick.is_some_and(|pick| pick.max > 1) && self.picked.contains(&h))
                }
                Block::Play { cost, .. } => {
                    // the player who plays the card: its owner when the effect has the opponent play their own cards
                    let actor = if sel.filter.side == Side::Opponent { o } else { player };
                    let budget = match cost {
                        PlayCost::Pay(amount) if !payment && deferred_pick(&self.game.ruleset, block, sel) => {
                            let already_picked = self.picked.iter().filter(|&&target| self.find(target).is_some_and(|(seat, _, _)| seat == actor)).count();
                            PlayCost::Pay(amount.saturating_mul(already_picked as i64 + 1))
                        }
                        _ => *cost,
                    };
                    !self.is_unit_zone(z) && def.needs.is_empty() && !def.is_response_only() && self.play_affordable(actor, budget) && self.may_play(actor, z, inst, Some(*cost)) && !self.no_play_by_effect(inst)
                }
                // A unit is a candidate unless the grant would add nothing to it (a provably pointless choice): with a lasting
                // duration, unless it already has the flags for at least that long.
                // negating a card that is already negated still lets a later step act on "that card": every unit is offered
                Block::Grant { flag, also, .. } if also.is_empty() && self.game.ruleset.flags[*flag].meaning == FlagMeaning::EffectsNegated => self.is_unit_zone(z),
                Block::Grant { flag, also, duration, .. } if duration.is_lasting() => {
                    self.grant_zone_ok(z, *flag, also) && std::iter::once(flag).chain(also.iter()).any(|f| !self.grant_adds_nothing(o, inst, *f, *duration, player))
                }
                Block::Grant { flag, also, .. } => self.is_unit_zone(z) && std::iter::once(flag).chain(also.iter()).any(|f| !self.flag_on(None, o, z, inst, *f)),
                Block::Reveal { .. } => !inst.face_up && self.game.ruleset.zones[z].visibility != Visibility::Public,
                Block::TurnFace { up, .. } => inst.face_up != *up && self.game.ruleset.zones[z].damage.is_some(),
                _ => true,
            }
        });
        c
    }

    /// May player `p` play the card `inst` lying in `zone` (no `no-play` rule of theirs forbids it)?
    pub(crate) fn may_play(&self, p: usize, zone: usize, inst: &CardInst, effect_cost: Option<PlayCost>) -> bool {
        let ok = self.players[p].rules.iter().all(|r| match r.rule(self.game) {
            PlayerRule::NoPlay { filter, from, allow_free_effects } => {
                (*allow_free_effects && effect_cost == Some(PlayCost::Free))
                    || !((from.is_empty() || from.contains(&zone)) && filter.kind_ok(self.game.cards[inst.def].kind) && self.matches_with_any_zone(p, zone, inst, filter))
            }
            _ => true,
        });
        if !ok {
            crate::cov::hit("player-rule-no-play");
        }
        ok
    }

    /// How much player `p`'s `next-play-cost` rules lower the play cost of the card `inst` in their zone `zone` (the hand only).
    pub(crate) fn next_play_reduction(&self, p: usize, zone: usize, inst: &CardInst) -> i64 {
        if self.players[p].rules.is_empty() {
            return 0;
        }
        self.players[p]
            .rules
            .iter()
            .filter_map(|r| match r.rule(self.game) {
                PlayerRule::NextPlayCost { filter, amount } if filter.has_zone(zone) && filter.kind_ok(self.game.cards[inst.def].kind) && self.matches_with_any_zone(p, zone, inst, filter) => Some(*amount),
                _ => None,
            })
            .sum()
    }

    /// Does the card say it cannot be played by effects (a printed flag with that meaning)?
    pub(crate) fn no_play_by_effect(&self, inst: &CardInst) -> bool {
        let rs = &self.game.ruleset;
        let no = self.game.cards[inst.def].flags.iter().any(|&f| rs.flags[f].meaning == FlagMeaning::NoPlayByEffect);
        if no {
            crate::cov::hit("no-play-by-effect");
        }
        no
    }

    /// Is player `p` bound by a `no-life-to-hand` rule (their own effects cannot add their Life cards to their hand)?
    /// Is the player barred from drawing by their own effects (`no-draw`)?
    pub(crate) fn no_draw(&self, p: usize) -> bool {
        !self.players[p].rules.is_empty() && self.players[p].rules.iter().any(|r| matches!(r.rule(self.game), PlayerRule::NoDraw))
    }
    pub(crate) fn no_buffer_to_hand(&self, p: usize) -> bool {
        self.players[p].rules.iter().any(|r| matches!(r.rule(self.game), PlayerRule::NoBufferToHand))
    }

    fn face_up_buffer_rule(&self, owner: usize) -> FaceUpBufferRule {
        self.game.ruleset.roles.primary_unit.and_then(|zone| self.players[owner].zones[zone].first())
            .map_or(FaceUpBufferRule::Default, |unit| self.game.cards[unit.def].rules.face_up_buffer)
    }

    fn redirects_buffer_hand_move(&self, owner: usize, from: usize, to: usize, card: &CardInst) -> bool {
        card.face_up && Some(from) == self.game.ruleset.damage_zone && to == self.game.ruleset.roles.hand
            && self.face_up_buffer_rule(owner) == FaceUpBufferRule::ReplaceHandWithLibrary
    }

    /// Is player `p` bound by a `no-ready-resources` rule against an effect of a card of kind `kind`?
    pub(crate) fn no_ready_resources(&self, p: usize, kind: usize) -> bool {
        self.players[p].rules.iter().any(|r| matches!(r.rule(self.game), PlayerRule::NoReadyResources { by_kind } if by_kind.is_none_or(|k| k == kind)))
    }

    /// Would moving a card of zone `zone` owned by `owner` to `to` be a Life card added to the hand by an effect of `controller` that
    /// a `no-life-to-hand` rule forbids?
    pub(crate) fn buffer_to_hand_barred(&self, controller: usize, owner: usize, zone: usize, to: usize) -> bool {
        owner == controller && Some(zone) == self.game.ruleset.damage_zone && to == self.game.ruleset.roles.hand && self.no_buffer_to_hand(controller)
    }

    /// May player `p`'s unit `inst` (on the board) block: no `no-block` rule of theirs names it (a filtered rule reads the unit as it
    /// is now)?
    pub(crate) fn may_block_with(&self, p: usize, zone: usize, inst: &CardInst) -> bool {
        let ok = self.players[p].rules.iter().all(|r| match r.rule(self.game) {
            PlayerRule::NoBlock(Some(f)) => !(f.kind_ok(self.game.cards[inst.def].kind) && self.matches_with_any_zone(p, zone, inst, f)),
            _ => true,
        });
        if !ok {
            crate::cov::hit("player-rule-no-block-filtered");
        }
        ok
    }

    /// May player `p`'s units block (no `no-block` rule)?
    pub(crate) fn may_block(&self, p: usize) -> bool {
        !self.players[p].rules.iter().any(|r| matches!(r.rule(self.game), PlayerRule::NoBlock(None)))
    }

    /// The card tests of a filter, wherever the card lies (the filter's zones are not tested).
    pub(crate) fn matches_with_any_zone(&self, owner: usize, zone: usize, inst: &CardInst, f: &Filter) -> bool {
        self.matches_with(owner, zone, inst, f, false)
    }

    /// May the unit not be rested (rule 1-3-3)? `by_opponent`: an opponent of its owner would rest it.
    pub(crate) fn cannot_rest(&self, owner: usize, zone: usize, inst: &CardInst, by_opponent: bool) -> bool {
        self.has_flag(owner, zone, inst, FlagMeaning::CannotBeRested) || (by_opponent && self.has_flag(owner, zone, inst, FlagMeaning::CannotBeRestedByOpponentEffects))
    }

    /// Does the condition hold for an effect controlled by `player` whose source card is `source`?
    pub fn cond_holds(&self, player: usize, source: Option<Handle>, c: &Cond) -> bool {
        // With several players named the condition must hold for every one of them.
        match *c {
            Cond::Counter { counter, op, value, who } => self.who_players(who, player).iter().all(|&p| op.test(self.players[p].counters[counter], value)),
            Cond::ZoneCount { zone, op, value, who } => {
                self.who_players(who, player).iter().all(|&p| op.test(self.players[p].zones[zone].len() as i64, value))
            }
            Cond::Turn { mine } => (self.active == player) == mine,
            Cond::Attached { op, value } => {
                source.and_then(|h| self.find(h)).is_some_and(|(o, z, i)| op.test(self.players[o].zones[z][i].attached.len() as i64, value))
            }
            Cond::PlayedThisTurn => {
                crate::cov::hit("cond-played-this-turn");
                self.turn > 0 && source.and_then(|h| self.find(h)).is_some_and(|(o, z, i)| self.is_unit_zone(z) && self.players[o].zones[z][i].entered == self.turn)
            }
            Cond::Rested { rested } => source.and_then(|h| self.find(h)).is_some_and(|(o, z, i)| self.is_unit_zone(z) && self.players[o].zones[z][i].rested == rested),
            Cond::Count { ref filter, op, value } => {
                crate::cov::hit("cond-count");
                op.test(self.candidates_from(player, filter, false, source).len() as i64, value)
            }
            Cond::Compare { ref left, op, ref right } => {
                crate::cov::hit("cond-compare");
                op.test(self.amount(player, source, left), self.amount(player, source, right))
            }
            Cond::OwnTurnNumber { op, value } => {
                crate::cov::hit("cond-own-turn-number");
                self.active == player && self.turns.get(player).is_some_and(|&t| op.test(t as i64, value))
            }
            Cond::Any(ref alts) => {
                crate::cov::hit("cond-any");
                alts.iter().any(|all| all.iter().all(|c| self.cond_holds(player, source, c)))
            }
            // read by the `check` block, which knows the remembered card
            Cond::ThatCard(_) | Cond::ThatCardNumber { .. } | Cond::ThatCardInPlay | Cond::ThatCardGone | Cond::ThatCardInZone { .. } => false,
            // read by the state, which knows the pending attack
            Cond::AttackTarget(_) => false,
            Cond::ThisTurn { kind, ref filter } => {
                crate::cov::hit("cond-this-turn");
                (0..self.players.len()).any(|q| {
                    self.players[q].turn_log.iter().any(|m| {
                        m.kind == kind
                            && match kind {
                                // the effect's own card fought a card of the filter's side
                                MarkKind::Battled => q == player && m.unit.is_some() && m.unit == source && self.side_ok(player, m.other, filter.side),
                                _ => self.side_ok(player, q, filter.side),
                            }
                            && filter.matches_def(self.game, m.def)
                    })
                })
            }
        }
    }

    /// How many times a scale counts (`floor(by / every)`, never below 0).
    pub fn scale_times(&self, player: usize, source: Option<Handle>, sc: &Scale) -> i64 {
        (self.amount(player, source, &sc.by) / sc.every.max(1)).max(0)
    }

    /// The stat amount of a continuous effect, multiplied by its scale if it has one. The count is read in base mode (as the
    /// conditions of continuous effects are), so a scale can never depend on the effects it feeds.
    fn cont_amount(&self, controller: usize, src: &CardInst, c: &Continuous, amount: i64) -> i64 {
        if self.game.ruleset.fixed_point_conditions {
            return self.continuous_outputs.borrow().get(&continuous_key(src.handle, c)).and_then(|out| out.amount).unwrap_or(amount);
        }
        match &c.scale {
            None => amount,
            Some(sc) => {
                crate::cov::hit("continuous-scaled");
                let was = self.base_mode.replace(true);
                let times = self.scale_times(controller, Some(src.handle), sc);
                self.base_mode.set(was);
                amount.saturating_mul(times)
            }
        }
    }

    /// The value of an [`Amount`] for an effect controlled by `player` whose card is `source`.
    pub fn amount(&self, player: usize, source: Option<Handle>, a: &Amount) -> i64 {
        match a {
            Amount::Value(v) => *v,
            Amount::Cards(f) => self.candidates_from(player, f, false, source).len() as i64,
            Amount::Attached(f) => self
                .candidates_from(player, f, false, source)
                .iter()
                .filter_map(|&(_, h)| self.find(h))
                .map(|(o, z, i)| self.players[o].zones[z][i].attached.len() as i64)
                .sum(),
            Amount::Sum(v) => v.iter().fold(0i64, |acc, x| acc.saturating_add(self.amount(player, source, x))),
            Amount::Number => {
                crate::cov::hit("amount-number");
                self.number.unwrap_or(0)
            }
            Amount::Total(f, stat) => {
                crate::cov::hit("amount-total");
                self.candidates_from(player, f, false, source)
                    .iter()
                    .filter_map(|&(_, h)| self.find(h))
                    .map(|(o, z, i)| self.stat(o, z, &self.players[o].zones[z][i], *stat))
                    .fold(0i64, |acc, x| acc.saturating_add(x))
            }
            Amount::Names(f) => {
                crate::cov::hit("amount-names");
                let mut names: Vec<&str> = self
                    .candidates_from(player, f, false, source)
                    .iter()
                    .filter_map(|&(_, h)| self.find(h))
                    .map(|(o, z, i)| self.game.cards[self.players[o].zones[z][i].def].name.as_str())
                    .collect();
                names.sort_unstable();
                names.dedup();
                names.len() as i64
            }
            Amount::ThatCard(stat) => {
                crate::cov::hit("amount-that-card");
                self.chosen.and_then(|h| self.find(h)).map_or(0, |(o, z, i)| self.game.cards[self.players[o].zones[z][i].def].stats.get(*stat).copied().unwrap_or(0))
            }
        }
    }
}

/// Can a player pay `cost` in the way `pay` says (a counter, or untired cards in a zone)?
pub(crate) fn can_pay(me: &PlayerState, pay: Pay, cost: i64) -> bool {
    match pay {
        Pay::Counter(c) => me.counters[c] >= cost,
        Pay::Rest(z) => me.zones[z].iter().filter(|c| !c.rested).count() as i64 >= cost,
    }
}

/// Mixed into the seed for the handle permutation (so it is a separate random stream).
pub(crate) const HANDLE_STREAM: u64 = 0x6a09_e667_f3bc_c908;


impl State {
    /// Start a game. Seat 0 moves first. `decks` are deck ids from the pack, one per seat
    /// (the ruleset says how many players there are).
    pub fn new<S: AsRef<str>>(game: Arc<Game>, seed: u64, decks: &[S]) -> Result<State, GameError> {
        let n = game.ruleset.players;
        if decks.len() != n {
            return Err(GameError::WrongPlayerCount { expected: n, got: decks.len() });
        }
        let mut deck_ids = vec![0usize; n];
        for i in 0..n {
            let d = decks[i].as_ref();
            deck_ids[i] = game.deck_index(d).ok_or_else(|| GameError::UnknownDeck(d.to_string()))?;
        }
        if let Some(setup) = &game.family {
            let fam = crate::family::FamilyState::new(setup, seed);
            let mut st = State::family_shell(game.clone(), seed, deck_ids, fam);
            st.sync_family();
            return Ok(st);
        }
        let rs = &game.ruleset;
        // Handles: a random permutation, drawn from a generator of its own so it does not
        // disturb the game's shuffles and does not follow deck order or card identity.
        let total: usize = deck_ids.iter().map(|&d| game.decks[d].cards.len()).sum();
        let mut handles: Vec<u32> = (0..total as u32).collect();
        Rng::new(seed ^ HANDLE_STREAM).shuffle(&mut handles);
        let mut next_handle = handles.into_iter();
        let mut players: Vec<PlayerState> = Vec::new();
        for p in 0..n {
            let mut zones: Vec<Vec<CardInst>> = vec![Vec::new(); rs.zones.len()];
            for &ci in &game.decks[deck_ids[p]].cards {
                let handle = Handle(next_handle.next().expect("one handle per card"));
                let zone = rs.kinds[game.cards[ci].kind].start_zone.unwrap_or(rs.roles.library);
                zones[zone].push(CardInst::new(ci, handle));
            }
            let counters = rs.counters.iter().map(|c| c.initial).collect();
            players.push(PlayerState { zones, counters, known_bottom: Vec::new(), known_top: Vec::new(), rules: Vec::new(), delayed: Vec::new(), deck_out_pending: false, turn_log: Vec::new(), extra_turns: 0 });
        }
        let mut st = State {
            game: GameRef(game.clone()),
            seed,
            deck_ids,
            rng: Rng::new(seed),
            turn: 1,
            active: 0,
            phase: 0,
            phase_started: false,
            place_given_at_turn_start: None,
            actions_this_turn: 0,
            players,
            alive: vec![true; n],
            stack: Vec::new(),
            prompt: None,
            result: None,
            history: Vec::new(),
            setup_deck_outs: Some(vec![false; n]),
            queued: Vec::new(),
            queued_taken: Vec::new(),
            queued_damage: None,
            picked: Vec::new(),
            memories: Vec::new(),
            revealed_buffer: Vec::new(),
            cost_reveals: Vec::new(),
            event_from: None,
            buffer_leaving: None,
            first_seat: 0,
            turns_taken: vec![0; n],
            used: Vec::new(),
            ending: false,
            steps: 0,
            audit: None,
            shuffled: None,
            resource_picks: Vec::new(),
            family: None,
        };
        // The setup steps run as the bottom task of the queue, so a question (first player,
        // mulligan) can be open in the middle of them and a save or observation can hold it.
        st.stack.push(Task::Setup { step: 0, pos: 0 });
        st.advance();
        Ok(st)
    }

    // ------------------------------------------------------------ read access

    /// A state for a family game: the generic fields hold start values and mirror the family state.
    fn family_shell(game: Arc<Game>, seed: u64, deck_ids: Vec<usize>, fam: crate::family::FamilyState) -> State {
        let n = deck_ids.len();
        State {
            game: GameRef(game),
            seed,
            deck_ids,
            rng: Rng::new(seed),
            turn: 1,
            active: 0,
            phase: 0,
            phase_started: false,
            place_given_at_turn_start: None,
            actions_this_turn: 0,
            players: Vec::new(),
            alive: vec![true; n],
            stack: Vec::new(),
            prompt: None,
            result: None,
            history: Vec::new(),
            setup_deck_outs: None,
            queued: Vec::new(),
            queued_taken: Vec::new(),
            queued_damage: None,
            first_seat: 0,
            turns_taken: vec![0; n],
            used: Vec::new(),
            ending: false,
            steps: 0,
            audit: None,
            shuffled: None,
            resource_picks: Vec::new(),
            picked: Vec::new(),
            memories: Vec::new(),
            revealed_buffer: Vec::new(),
            cost_reveals: Vec::new(),
            event_from: None,
            buffer_leaving: None,
            family: Some(Box::new(fam)),
        }
    }

    /// Copy the family state's turn, active seat and result into the generic fields.
    fn sync_family(&mut self) {
        if let Some(f) = &self.family {
            self.turn = f.turn();
            self.active = f.actor();
            self.result = f.result();
        }
    }

    pub fn game(&self) -> &Arc<Game> {
        &self.game.0
    }
    pub fn seed(&self) -> u64 {
        self.seed
    }
    pub fn turn(&self) -> u32 {
        self.turn
    }
    pub fn active_player(&self) -> usize {
        self.active
    }
    pub fn phase_name(&self) -> &str {
        if let Some(f) = &self.family {
            return f.phase_name();
        }
        &self.game.0.ruleset.phases[self.phase].name
    }
    /// The name of the rules family this game plays by (`knock-rummy`), or `None` for an ordinary pack.
    pub fn family_name(&self) -> Option<&'static str> {
        self.game.0.family_name()
    }
    pub fn result(&self) -> Option<&GameResult> {
        self.result.as_ref()
    }
    pub fn is_over(&self) -> bool {
        self.result.is_some()
    }
    /// The recorded sequence of choices applied so far.
    pub fn history(&self) -> &[Choice] {
        &self.history
    }
    /// Who must choose next (`None` when the game is over).
    pub fn decision_maker(&self) -> Option<usize> {
        if let Some(f) = &self.family {
            return f.decision_maker();
        }
        if self.result.is_some() {
            None
        } else if let Some(p) = &self.prompt {
            Some(p.player)
        } else {
            Some(self.active)
        }
    }

    // ------------------------------------------------------------ small helpers

    fn counter_def(&self, c: usize) -> &CounterDef {
        &self.game.0.ruleset.counters[c]
    }

    fn set_counter(&mut self, p: usize, c: usize, v: i64) {
        let def = self.counter_def(c);
        let mut v = v.max(def.min);
        if let Some(m) = def.max {
            v = v.min(m);
        }
        self.players[p].counters[c] = v;
    }

    /// A read-only view of the position for evaluating stats, flags, conditions and filters.
    pub(crate) fn ctx(&self) -> Ctx<'_> {
        Ctx::new(&self.game.0, &self.players, &self.alive, self.active).at_turn(self.turn).with_picked(&self.picked).with_turns(&self.turns_taken)
    }

    /// The effective value of a stat on a card (continuous effects included). The card is found by
    /// its handle, so it may be a copy taken from the state.
    #[allow(dead_code)]
    pub(crate) fn stat_value(&self, inst: &CardInst, stat: usize) -> i64 {
        match self.locate(inst.handle) {
            Some((o, z, _)) => self.ctx().stat(o, z, inst, stat),
            None => stat_of(&self.game.0.ruleset, &self.game.0.cards, inst, stat, true),
        }
    }

    /// The names of the decks the seats play (host-level: observations of a secret-deck ruleset
    /// leave the other seats' decks out).
    pub fn deck_names(&self) -> Vec<String> {
        self.deck_ids.iter().map(|&d| self.game.0.decks[d].id.clone()).collect()
    }

    /// Does a seat selector with a turn number (0: every turn) apply to seat `p` in its current turn?
    fn seat_turn_applies(&self, seat: SeatSel, turn: u32, p: usize) -> bool {
        let seat_ok = match seat {
            SeatSel::Seat(s) => s == p,
            SeatSel::FirstPlayer => p == self.first_seat,
            SeatSel::NotFirstPlayer => p != self.first_seat,
            SeatSel::All => true,
        };
        seat_ok && (turn == 0 || self.turns_taken[p] == turn)
    }
    /// Does a turn rule of the ruleset apply to seat `p` in its current turn?
    fn turn_rule_applies(&self, r: &TurnRule, p: usize) -> bool {
        self.seat_turn_applies(r.seat, r.turn, p)
    }
    fn may_attack_now(&self, p: usize) -> bool {
        !self.game.0.ruleset.turn_rules.iter().any(|r| r.no_attack && self.turn_rule_applies(r, p))
    }
    fn skips_draw(&self, p: usize) -> bool {
        self.game.0.ruleset.turn_rules.iter().any(|r| r.no_draw && self.turn_rule_applies(r, p))
    }

    fn end_game(&mut self, winner: Option<usize>, reason: EndReason) {
        if self.result.is_none() {
            self.result = Some(GameResult { winner, reason });
            self.stack.clear();
            self.prompt = None;
        }
    }

    fn n_players(&self) -> usize {
        self.players.len()
    }

    /// The next player still in the game after `p` in turn order (`p` itself if nobody else is).
    pub(crate) fn next_alive(&self, p: usize) -> usize {
        let n = self.n_players();
        (1..=n).map(|i| (p + i) % n).find(|&q| self.alive[q]).unwrap_or(p)
    }

    /// Every player still in the game, `p` first, then in turn order.
    pub(crate) fn each_player(&self, p: usize) -> Vec<usize> {
        let n = self.n_players();
        (0..n).map(|i| (p + i) % n).filter(|&q| self.alive[q]).collect()
    }

    /// The opponents of `p`, as the ruleset defines them, in turn order after `p`.
    pub(crate) fn opponents(&self, p: usize) -> Vec<usize> {
        let n = self.n_players();
        let mut out: Vec<usize> = (1..n).map(|i| (p + i) % n).filter(|&q| self.alive[q]).collect();
        if self.game.0.ruleset.opponents == OpponentRule::NextSeat {
            out.truncate(1);
        }
        out
    }

    /// Players lose together: they are out of the game. If at most one player is left the game
    /// ends (that player wins, or nobody if all were eliminated at once). The reason of the
    /// first eliminated player is the one reported.
    fn eliminate(&mut self, out: Vec<(usize, EndReason)>) {
        if self.result.is_some() || out.is_empty() {
            return;
        }
        for (p, _) in &out {
            self.alive[*p] = false;
        }
        let left: Vec<usize> = (0..self.n_players()).filter(|&p| self.alive[p]).collect();
        let reason = out[0].1.clone();
        match left.len() {
            0 => self.end_game(None, reason),
            1 => self.end_game(Some(left[0]), reason),
            _ => {}
        }
    }

    fn check_end(&mut self) {
        if self.result.is_some() {
            return;
        }
        let game = self.game.0.clone();
        let mut lost: Vec<(usize, EndReason)> = Vec::new();
        let mut won: Vec<usize> = Vec::new();
        for p in 0..self.n_players() {
            if !self.alive[p] {
                continue;
            }
            for l in &game.ruleset.loss {
                if self.players[p].counters[l.counter] <= l.at_or_below {
                    let name = game.ruleset.counters[l.counter].name.clone();
                    lost.push((p, EndReason::CounterLoss { counter: name }));
                    break;
                }
            }
            // With `deck_out: on-empty` the library running dry loses at once (not only drawing from it), unless the player's leader
            // changes that (rule 1-3-1): they win instead, or lose at the end of the turn.
            if game.ruleset.deck_out == DeckOutRule::OnEmpty && !lost.iter().any(|(q, _)| *q == p) && self.players[p].zones[game.ruleset.roles.library].is_empty() {
                match self.primary_unit_deck_out(p) {
                    DeckOutChange::Lose => lost.push((p, EndReason::DeckOut)),
                    DeckOutChange::Win => won.push(p),
                    DeckOutChange::EndOfTurn => {
                        if !self.players[p].deck_out_pending {
                            crate::cov::hit("deck-out-end-of-turn");
                        }
                        self.players[p].deck_out_pending = true;
                    }
                }
            }
        }
        if let Some(&w) = won.first() {
            // rule 1-2-5: the game ends with that player's win (a simultaneous loss of theirs cannot be, their library is what ran out)
            crate::cov::hit("deck-out-win");
            self.end_game(Some(w), EndReason::DeckOut);
            return;
        }
        self.eliminate(lost);
    }

    /// The deck-out change of player `p`'s leader (rule 1-3-1: "under the rules of this game").
    fn primary_unit_deck_out(&self, p: usize) -> DeckOutChange {
        let g = &self.game.0;
        g.ruleset.roles.primary_unit.and_then(|z| self.players[p].zones[z].first()).map_or(DeckOutChange::Lose, |c| {
            let rule = g.cards[c.def].rules.deck_out;
            if rule != DeckOutChange::Lose && self.ctx().negated(c) { DeckOutChange::Lose } else { rule }
        })
    }

    /// Move one card from the top of `from` to the end of `to`. Returns false (and ends
    /// the game, the drawer loses) if `from` is empty.
    fn draw_one(&mut self, p: usize, from: usize, to: usize) -> bool {
        if self.players[p].zones[from].is_empty() {
            if from != self.game.0.ruleset.roles.library {
                return false; // only running out of the library loses; other zones just run dry
            }
            let lose = self.primary_unit_deck_out(p) == DeckOutChange::Lose;
            match &mut self.setup_deck_outs {
                Some(outs) => outs[p] = true,
                // a leader's rule may say running out does not lose (it is handled when the library runs dry)
                None if !lose => {}
                None => self.eliminate(vec![(p, EndReason::DeckOut)]),
            }
            return false;
        }
        let at = self.resource_take_index(p, from);
        let c = self.take_from(p, from, at);
        self.put_in(p, to, c);
        true
    }

    /// Where the next card taken from zone `zone` of `p` lies: the top, or in the resource deck the first card that is always
    /// taken first (a format's resource variant).
    fn resource_take_index(&self, p: usize, zone: usize) -> usize {
        if Some(zone) != self.game.0.ruleset.roles.resource_deck {
            return 0;
        }
        self.players[p].zones[zone].iter().position(|c| self.game.0.cards[c.def].resource_first).unwrap_or(0)
    }

    /// A card drawn by an effect (not by a turn step or the setup): `draw_one`, then the `on-draw` event of the player.
    fn draw_by_effect(&mut self, p: usize) -> bool {
        let roles = self.game.0.ruleset.roles;
        let drew = self.draw_one(p, roles.library, roles.hand);
        if drew && self.game.0.trigger_mask & Trigger::OnDraw.bit() != 0 {
            crate::cov::hit("on-draw");
            self.fire_player_event(Trigger::OnDraw, p);
        }
        drew
    }

    /// Fire an event about player `p` with no card as its subject (their leader stands in for it, as for `on-damaged`).
    fn fire_player_event(&mut self, trigger: Trigger, p: usize) {
        let lh = self.game.0.ruleset.roles.primary_unit.and_then(|z| self.players[p].zones[z].first()).map(|c| (c.handle, c.def));
        if let Some((h, d)) = lh {
            self.fire_event(trigger, p, h, d, false);
        }
    }

    /// Note something that happened this turn to player `p` (only in packs with a condition that reads it).
    pub(crate) fn mark_turn(&mut self, p: usize, kind: MarkKind, def: usize, unit: Option<Handle>, other: usize) {
        if self.game.0.any_turn_log || kind == MarkKind::Revealed {
            crate::cov::hit("turn-log");
            self.players[p].turn_log.push(TurnMark { kind, def, unit, other });
        }
    }

    fn give_pool_card(&mut self, unit: Handle, resource: Handle) {
        let Some((owner, zone, index)) = self.locate(unit) else { return };
        let Some((resource_owner, pool, i)) = self.locate(resource) else { return };
        if owner != resource_owner {
            return;
        }
        let mut card = self.take_from(owner, pool, i);
        card.rested = false;
        card.clear_temp();
        self.players[owner].zones[zone][index].attached.push(card);
        self.given(owner, unit);
    }

    /// A resource card was just given to the unit `unit` of player `owner` (rule 6-5-5-1): its `on-given` event.
    fn given(&mut self, owner: usize, unit: Handle) {
        if self.game.0.trigger_mask & Trigger::OnGiven.bit() == 0 {
            return;
        }
        if let Some((o, z, i)) = self.locate(unit) {
            crate::cov::hit("on-given");
            let d = self.players[o].zones[z][i].def;
            self.fire_event(Trigger::OnGiven, owner, unit, d, false);
        }
    }

    /// Keep `known_bottom` a true suffix of the library: drop the front entries that no longer
    /// match (a card was drawn or moved).
    pub(crate) fn refresh_known(&mut self, p: usize) {
        let lib = self.game.0.ruleset.roles.library;
        let ps = &mut self.players[p];
        let n = ps.zones[lib].len();
        let mut k = ps.known_bottom.len().min(n);
        while k > 0 {
            let tail = &ps.zones[lib][n - k..];
            let known = &ps.known_bottom[ps.known_bottom.len() - k..];
            if tail.iter().zip(known).all(|(c, h)| c.handle == *h) {
                break;
            }
            k -= 1;
        }
        let len = ps.known_bottom.len();
        ps.known_bottom.drain(..len - k);
        // A newly unknown top hides everything below it. A removed card is deleted from the known prefix by take_from.
        let known = ps.zones[lib].iter().zip(&ps.known_top).take_while(|(c, h)| c.handle == **h).count();
        ps.known_top.truncate(known);
    }

    /// Take the card at `pos` out of a zone of `p`. A library the player has partly learned stays
    /// consistent: `known_bottom` is refreshed at every move.
    pub(crate) fn take_from(&mut self, p: usize, zone: usize, pos: usize) -> CardInst {
        let c = self.players[p].zones[zone].remove(pos);
        self.set_setup_deck_changed(p, zone, true);
        self.cost_reveals.retain(|&handle| handle != c.handle);
        self.forget_effect_reveal(c.handle);
        for rule in &mut self.players[p].rules {
            if let Some(eligible) = &mut rule.eligible {
                eligible.retain(|&handle| handle != c.handle);
            }
        }
        if self.ctx().fighter_zones().any(|fighter| fighter == zone) {
            for task in &mut self.stack {
                if let Task::Battle { source, target, step, .. } = task {
                    if *step == 0 && (*source == c.handle || *target == TargetRef::Unit(c.handle)) {
                        *step = BATTLE_INTERRUPTED;
                    }
                }
            }
        }
        // A card that changes zones is a new object: it has not used its once-per-turn abilities (the
        // per-name limits, which belong to the name and not to the card, stay).
        self.used.retain(|u| !matches!(u, Used::Card(h, _) if *h == c.handle));
        // Rule 3-1-6: what cards remember about this card (or what it remembered) is forgotten with it.
        if !self.memories.is_empty() {
            let h = c.handle;
            self.memories.retain(|(s, t)| *s != h && *t != h);
        }
        // Rule 3-1-6: an effect kept for the end of the turn about this card (as its own card or as "that card") is forgotten.
        if self.players.iter().any(|ps| !ps.delayed.is_empty()) {
            let game = self.game.0.clone();
            let h = c.handle;
            for ps in self.players.iter_mut() {
                ps.delayed.retain(|d| {
                    let (src, that) = d.binds(&game);
                    let gone = (src && d.source == h) || (that && d.chosen == Some(h));
                    if gone {
                        crate::cov::hit("delayed-forgotten");
                    }
                    !gone
                });
            }
        }
        if zone == self.game.0.ruleset.roles.library {
            self.players[p].known_top.retain(|&h| h != c.handle);
            self.refresh_known(p);
        }
        if Some(zone) == self.game.0.ruleset.damage_zone && self.game.0.trigger_mask & Trigger::OnBufferLeft.bit() != 0 {
            self.buffer_leaving = Some((p, c.handle));
        }
        if Some(zone) == self.game.0.ruleset.damage_zone && self.players[p].zones[zone].is_empty() && self.game.0.trigger_mask & Trigger::OnBufferEmpty.bit() != 0 {
            // the last card left the damage zone: "when your number of Life cards becomes 0"
            crate::cov::hit("on-life-empty");
            self.fire_player_event(Trigger::OnBufferEmpty, p);
        }
        c
    }

    /// Put a card at the end of a zone of `p`. The overflow rule: a zone with a capacity that is
    /// already full sends the card to the trash instead (the trash and the library never have a
    /// capacity, which the loader checks), so the engine can never reach a state its own save
    /// loader refuses.
    ///
    /// The entry rule is the same for every way in: a card arriving in the zone its kind is played
    /// to enters tired if the kind says so (`enters_rested`), and a card arriving anywhere else is
    /// untired. Moving a card onto the board with an effect therefore does what playing it does,
    /// except that its `on-play` effects do not fire (only playing is playing).
    pub(crate) fn put_in(&mut self, p: usize, zone: usize, inst: CardInst) {
        self.put_at(p, zone, inst, false);
    }

    /// `put_in`, optionally on the top of the zone (position 0) instead of the end. Returns the zone the
    /// card really went to (the trash if the zone was full).
    pub(crate) fn put_at(&mut self, p: usize, zone: usize, mut inst: CardInst, top: bool) -> usize {
        let zone = self.zone_with_room(p, zone);
        let rs = &self.game.0.ruleset;
        let kind = &rs.kinds[self.game.0.cards[inst.def].kind];
        inst.rested = kind.enters_rested && kind.play_to == zone;
        inst.face_up = false;
        // a resource card that went back to the resource deck is a new card (rule 3-1-6): no status or bonus follows it there
        if Some(zone) == rs.roles.resource_deck {
            inst.clear_temp();
        }
        if zone == rs.roles.board {
            inst.entered = self.turn;
        }
        let (handle, def) = (inst.handle, inst.def);
        // a card that moved to another area is a new card (rule 3-1-6): what it fought this turn is not remembered of it
        if self.game.0.any_turn_log && zone != self.game.0.ruleset.roles.board {
            for ps in self.players.iter_mut() {
                ps.turn_log.retain(|m| !(m.kind == MarkKind::Battled && m.unit == Some(handle)));
            }
        }
        if top {
            self.players[p].zones[zone].insert(0, inst);
        } else {
            self.players[p].zones[zone].push(inst);
        }
        if zone == self.game.0.ruleset.roles.library {
            self.set_setup_deck_changed(p, zone, true);
            self.refresh_known(p);
        }
        // a card that left a damage zone for another zone: `on-life-left` (whose zone it was, where it went)
        if let Some((owner, h)) = self.buffer_leaving.take() {
            if h == handle && Some(zone) != self.game.0.ruleset.damage_zone {
                crate::cov::hit("life-left");
                let was = self.event_from.replace(zone);
                self.fire_event(Trigger::OnBufferLeft, owner, handle, def, false);
                self.event_from = was;
            }
        }
        zone
    }

    fn zone_with_room(&self, owner: usize, zone: usize) -> usize {
        let rules = &self.game.0.ruleset;
        if rules.zones[zone].capacity.is_some_and(|cap| self.players[owner].zones[zone].len() as u64 >= cap as u64) {
            rules.roles.trash
        } else {
            zone
        }
    }

    pub(crate) fn put_moved(&mut self, p: usize, from: usize, zone: usize, inst: CardInst, top: bool) -> usize {
        let payment = matches!(self.stack.last(), Some(Task::Effect(effect)) if effect.stage == 3)
            || matches!(self.stack.last(), Some(Task::AttackPayment { .. }));
        self.put_moved_with_reveal(p, from, zone, inst, top, payment)
    }

    fn put_moved_with_reveal(&mut self, p: usize, from: usize, zone: usize, inst: CardInst, top: bool, payment: bool) -> usize {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        if self.ctx().redirects_buffer_hand_move(p, from, zone, &inst) {
            return self.put_buffer_at_library_bottom(p, inst);
        }
        let secret = |z: usize| rs.zones[z].visibility != Visibility::Public;
        let open_face_up = |z: usize| rs.zones[z].damage.is_some_and(|d| d.face_up_open);
        let reveal = rs.reveal_secret_moves && secret(from) && secret(zone) && !(inst.face_up && open_face_up(from));
        let (handle, def) = (inst.handle, inst.def);
        let went = self.put_at(p, zone, inst, top);
        if reveal && secret(went) {
            crate::cov::hit("secret-move-revealed");
            if rs.scoped_reveals {
                self.mark_turn(p, MarkKind::Revealed, def, None, p);
            }
            if !open_face_up(went)
                && let Some(index) = self.players[p].zones[went].iter().position(|card| card.handle == handle)
            {
                if payment && rs.scoped_reveals && rs.reveal_ends_with_cost {
                    self.players[p].zones[went][index].face_up = true;
                    self.cost_reveals.push(handle);
                } else {
                    self.reveal_for_effect(p, went, index);
                }
            }
        }
        went
    }

    fn put_buffer_at_library_bottom(&mut self, player: usize, card: CardInst) -> usize {
        let library = self.game.0.ruleset.roles.library;
        let handle = card.handle;
        crate::cov::hit("face-up-life-to-deck");
        let destination = self.put_at(player, library, card, false);
        if destination == library {
            self.players[player].known_bottom.retain(|&known| known != handle);
            self.players[player].known_bottom.push(handle);
        }
        destination
    }

    /// Pay `cost` as `pay` says: lower a counter, or tire that many untired cards of a zone (the first
    /// ones in zone order; the cards are interchangeable to the player, so no question is asked).
    pub(crate) fn pay(&mut self, p: usize, pay: Pay, cost: i64) {
        match pay {
            Pay::Counter(c) => {
                let left = self.players[p].counters[c].saturating_sub(cost);
                self.set_counter(p, c, left);
            }
            Pay::Rest(z) => {
                let pool = self.pool_zone() == Some(z);
                let candidates: Vec<Handle> = if pool { self.players[p].zones[z].iter().filter(|c| !c.rested).map(|c| c.handle).collect() } else { Vec::new() };
                let mut left = cost;
                for c in self.players[p].zones[z].iter_mut() {
                    if left <= 0 {
                        break;
                    }
                    if !c.rested {
                        c.rested = true;
                        left -= 1;
                    }
                }
                if pool {
                    let taken = candidates.iter().take(cost.max(0) as usize).copied().collect();
                    let next = self.resource_picks.len();
                    self.note_resource_pick(p, p, PickKind::Rest, candidates, taken);
                    if let Some(pick) = self.resource_picks.get_mut(next) {
                        pick.payment = true;
                    }
                }
            }
        }
    }

    /// The attach pool zone (the cost area), if the ruleset has an attach action.
    pub(crate) fn pool_zone(&self) -> Option<usize> {
        let rs = &self.game.0.ruleset;
        rs.attach.and_then(|i| if let ActionDef::Attach { pool, .. } = &rs.actions[i] { Some(*pool) } else { None })
    }

    /// Where the card `h` is: (owner, zone, index in the zone, index among the cards attached to that card).
    pub(crate) fn card_path(&self, h: Handle) -> Option<(usize, usize, usize, Option<usize>)> {
        for (o, ps) in self.players.iter().enumerate() {
            for (z, zone) in ps.zones.iter().enumerate() {
                for (i, c) in zone.iter().enumerate() {
                    if c.handle == h {
                        return Some((o, z, i, None));
                    }
                    if let Some(k) = c.attached.iter().position(|a| a.handle == h) {
                        return Some((o, z, i, Some(k)));
                    }
                }
            }
        }
        None
    }

    fn card_at_mut(&mut self, (o, z, i, k): (usize, usize, usize, Option<usize>)) -> &mut CardInst {
        let c = &mut self.players[o].zones[z][i];
        match k {
            Some(k) => &mut c.attached[k],
            None => c,
        }
    }

    /// Note a `ResourcePick` after a rule used `taken` (the first of `candidates`) without asking which, if the choice matters:
    /// the candidates are not all the same card and some were left.
    pub(crate) fn note_resource_pick(&mut self, decider: usize, owner: usize, kind: PickKind, candidates: Vec<Handle>, taken: Vec<Handle>) {
        if taken.is_empty() || taken.len() >= candidates.len() {
            return;
        }
        let mut defs: Vec<usize> = Vec::new();
        for &h in &candidates {
            let Some(path) = self.card_path(h) else { return };
            let c = self.card_at_mut(path);
            if !(c.mods.is_empty() && c.battle_mods.is_empty() && c.grants.is_empty() && c.lasting_mods.is_empty() && c.lasting_grants.is_empty() && c.base_sets.is_empty()) {
                return;
            }
            if !defs.contains(&c.def) {
                defs.push(c.def);
            }
        }
        if defs.len() < 2 {
            return;
        }
        crate::cov::hit("resource-pick");
        self.resource_picks.push(ResourcePick { decider, owner, kind, payment: false, candidates, taken, chosen: Vec::new() });
    }

    /// The candidates of the first open `ResourcePick` not chosen yet, each with its card.
    pub(crate) fn pick_remaining(&self) -> Vec<(Handle, usize)> {
        let Some(pick) = self.resource_picks.first() else { return Vec::new() };
        let ctx = self.ctx();
        pick.candidates.iter().filter(|h| !pick.chosen.contains(h)).filter_map(|&h| {
            let (o, z, i, k) = self.card_path(h)?;
            let c = &ctx.players[o].zones[z][i];
            Some((h, k.map_or(c.def, |k| c.attached[k].def)))
        }).collect()
    }

    /// The question of the first open `ResourcePick`: one card of each kind still open, or `None` when the rest is forced.
    pub(crate) fn resource_pick_options(&self) -> Option<Vec<Opt>> {
        let pick = self.resource_picks.first()?;
        let left = pick.taken.len().saturating_sub(pick.chosen.len());
        let remaining = self.pick_remaining();
        let mut reps: Vec<(Handle, usize)> = Vec::new();
        for &(h, d) in &remaining {
            if !reps.iter().any(|&(_, e)| e == d) {
                reps.push((h, d));
            }
        }
        if left == 0 || reps.len() < 2 || left >= remaining.len() {
            return None;
        }
        Some(reps.into_iter().map(|(h, _)| Opt::Card(h)).collect())
    }

    /// Ask the open `ResourcePick` questions; settle the ones whose answer is forced. True when a question is open.
    fn settle_resource_picks(&mut self) -> bool {
        while !self.resource_picks.is_empty() {
            if let Some(options) = self.resource_pick_options() {
                let decider = self.resource_picks[0].decider;
                self.prompt = Some(Prompt { player: decider, purpose: Purpose::ResourcePick, options, auto: false });
                return true;
            }
            // the rest is forced: fill with the first open candidates, then swap the cards the rule used for the chosen ones
            let remaining = self.pick_remaining();
            let mut pick = self.resource_picks.remove(0);
            let left = pick.taken.len().saturating_sub(pick.chosen.len());
            pick.chosen.extend(remaining.iter().take(left).map(|&(h, _)| h));
            let outs: Vec<Handle> = pick.taken.iter().filter(|h| !pick.chosen.contains(h)).copied().collect();
            let ins: Vec<Handle> = pick.chosen.iter().filter(|h| !pick.taken.contains(h)).copied().collect();
            for (out, inn) in outs.into_iter().zip(ins) {
                let (Some(po), Some(pi)) = (self.card_path(out), self.card_path(inn)) else { continue };
                let (dout, din) = (self.card_at_mut(po).def, self.card_at_mut(pi).def);
                let at_out = self.card_at_mut(po);
                at_out.def = din;
                at_out.handle = inn;
                let at_in = self.card_at_mut(pi);
                at_in.def = dout;
                at_in.handle = out;
            }
        }
        false
    }

    /// The answer to a `ResourcePick` question: `h` is one of the cards the rule uses. A card of the largest open kind takes as
    /// many cards of that kind as are still wanted.
    fn answer_resource_pick(&mut self, h: Handle) {
        let remaining = self.pick_remaining();
        let Some(&(_, def)) = remaining.iter().find(|(x, _)| *x == h) else { return };
        let count = |d: usize| remaining.iter().filter(|(_, e)| *e == d).count();
        let mut largest: Option<(usize, usize)> = None;
        for &(_, d) in &remaining {
            if largest.is_none_or(|(_, n)| count(d) > n) {
                largest = Some((d, count(d)));
            }
        }
        let pick = &mut self.resource_picks[0];
        let left = pick.taken.len().saturating_sub(pick.chosen.len());
        if largest.is_some_and(|(d, _)| d == def) {
            pick.chosen.extend(remaining.iter().filter(|(_, e)| *e == def).take(left).map(|&(x, _)| x));
        } else {
            pick.chosen.push(h);
        }
    }

    /// The unit that would be given the next card placed in the phase of `p` (the card of a holding `place_given` effect that can take it).
    fn place_given_target_handle(&self, p: usize) -> Option<Handle> {
        if !self.game.0.any_continuous {
            return None;
        }
        let ctx = self.ctx();
        ctx.active_effects().iter().find(|e| e.controller == p && e.c.place_given).map(|e| e.src.handle)
    }

    /// Give the resource card `c` of player `p` to their unit `unit` (a given card is neither active nor tired, rule 4-4-2).
    fn attach_given_card(&mut self, p: usize, unit: Handle, mut c: CardInst) {
        crate::cov::hit("place-given");
        c.rested = false;
        c.clear_temp();
        let Some((o, z, i)) = self.locate(unit) else {
            // the unit is gone: the card goes to the pool as it would have
            let rs = &self.game.0.ruleset;
            if let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) {
                self.players[p].zones[*pool].push(c);
            }
            return;
        };
        self.players[o].zones[z][i].attached.push(c);
        self.given(o, unit);
    }

    /// Send the cards attached to a unit back to its owner's pool (tired, if the rules say so).
    pub(crate) fn return_cards(&mut self, owner: usize, mut back: Vec<CardInst>) {
        let rs = &self.game.0.ruleset;
        let Some(ActionDef::Attach { pool, rules, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return };
        for c in &mut back {
            c.rested = rules.returns_rested;
        }
        let pool = *pool;
        self.players[owner].zones[pool].extend(back);
    }

    fn run_step(&mut self, step: &Step, p: usize, in_phase: bool) {
        match step {
            Step::Shuffle { zone } => {
                self.shuffle_zone(p, *zone);
            }
            Step::Draw { from, to, count, schedule, cap } => {
                let roles = self.game.0.ruleset.roles;
                // A turn rule may skip the draw of the turn (not the cards dealt at setup).
                if in_phase && *from == roles.library && *to == roles.hand && self.skips_draw(p) {
                    return;
                }
                // The first schedule rule that fits this seat and turn replaces the plain count.
                let rule = if in_phase { schedule.iter().find(|r| self.seat_turn_applies(r.seat, r.turn, p)) } else { None };
                if rule.is_some() {
                    crate::cov::hit("resource-schedule");
                }
                let n = rule.map_or(count[p], |r| r.count);
                for _ in 0..n {
                    if let Some(cap) = cap {
                        let attached: usize = self.players[p].zones.iter().flatten().map(|c| c.attached.len()).sum();
                        if (self.players[p].zones[*to].len() + attached) as u64 >= *cap as u64 {
                            crate::cov::hit("resource-cap");
                            return;
                        }
                    }
                    if !self.draw_one(p, *from, *to) {
                        return;
                    }
                    let rs = &self.game.0.ruleset;
                    if in_phase && Some(*from) == roles.resource_deck && let Some(ActionDef::Attach { pool, max_per_unit, .. }) = rs.attach.map(|index| &rs.actions[index])
                        && *pool == *to && let Some(unit) = self.place_given_at_turn_start.take()
                        && self.locate(unit).is_some_and(|(owner, zone, index)| owner == p && self.ctx().is_unit_zone(zone)
                            && self.players[owner].zones[zone][index].attached.len() < *max_per_unit as usize)
                        && let Some(card) = self.players[p].zones[*to].pop() {
                        self.attach_given_card(p, unit, card);
                    }
                }
            }
            Step::FillDamage { fill } => {
                let rs = &self.game.0.ruleset;
                let Some(dz) = rs.damage_zone else { return };
                let n = match fill {
                    BufferFill::Fixed(count) => i64::from(*count),
                    BufferFill::PrimaryUnitStat(stat) => rs.roles.primary_unit.and_then(|zone| self.players[p].zones[zone].first())
                        .map_or(0, |card| stat_of(rs, &self.game.0.cards, card, *stat, true).max(0)),
                };
                let lib = rs.roles.library;
                crate::cov::hit("leader-life");
                for _ in 0..n {
                    if self.players[p].zones[lib].is_empty() {
                        break;
                    }
                    let c = self.take_from(p, lib, 0);
                    self.put_in(p, dz, c);
                }
            }
            Step::Unrest { zone } => {
                // A card with a skip-refresh status stays rested; a lasting grant of such a status is used up by this refresh.
                let zone = *zone;
                let rs = &self.game.0.ruleset;
                let skip_flags: Vec<usize> = (0..rs.flags.len()).filter(|&f| rs.flags[f].meaning == FlagMeaning::SkipRefresh).collect();
                let stay: Vec<bool> = if skip_flags.is_empty() {
                    vec![false; self.players[p].zones[zone].len()]
                } else {
                    let ctx = self.ctx();
                    self.players[p].zones[zone].iter().map(|c| ctx.has_flag(p, zone, c, FlagMeaning::SkipRefresh)).collect()
                };
                for (c, stay) in self.players[p].zones[zone].iter_mut().zip(stay) {
                    if stay {
                        crate::cov::hit("refresh-skipped");
                    } else {
                        c.rested = false;
                    }
                    if !skip_flags.is_empty() {
                        c.lasting_grants.retain(|(f, _, _)| !skip_flags.contains(f));
                    }
                }
            }
            Step::AddCounter { counter, amount } => {
                let v = self.players[p].counters[*counter].saturating_add(*amount);
                self.set_counter(p, *counter, v);
            }
            Step::CopyCounter { from, to } => {
                let v = self.players[p].counters[*from];
                self.set_counter(p, *to, v);
            }
            Step::ExpireBonuses => {
                // Effects of this turn end; lasting ones end at the step of the turn they were given for (rule 6-2-1 for "until the
                // start of your next turn"; "until the end of ... next turn" ends here too, with nothing in between, open question 6).
                let turn = self.turn;
                let still_active = |until| {
                    let (deadline, end_phase) = split_deadline(until);
                    deadline > turn || (end_phase && deadline == turn)
                };
                for pl in &mut self.players {
                    pl.rules.retain(|r| still_active(r.until));
                    for z in &mut pl.zones {
                        for c in z {
                            c.mods.clear();
                            c.battle_mods.clear();
                            c.grants.clear();
                            c.lasting_mods.retain(|(_, _, until, _)| still_active(*until));
                            c.lasting_grants.retain(|(_, until, _)| still_active(*until));
                            c.base_sets.retain(|set| still_active(set.until));
                        }
                    }
                }
            }
            Step::ReturnAttached { active_only } => {
                for q in 0..self.n_players() {
                    if *active_only && q != p {
                        continue;
                    }
                    let mut back: Vec<CardInst> = Vec::new();
                    for z in &mut self.players[q].zones {
                        for c in z {
                            back.append(&mut c.attached);
                        }
                    }
                    self.return_cards(q, back);
                }
            }
            // Setup questions are asked by `step_setup`; they never run as plain steps.
            Step::FirstPlayer { .. } | Step::Mulligan | Step::StartEffects => {}
        }
    }

    // ------------------------------------------------------------ legal choices

    /// The choices the current decision-maker may make. Empty when the game is over.
    pub fn legal_choices(&self) -> Vec<Choice> {
        if let Some(f) = &self.family {
            return f.legal_choices();
        }
        if self.result.is_some() {
            return Vec::new();
        }
        if let Some(pr) = &self.prompt {
            return pr.options.iter().map(|o| o.choice()).collect();
        }
        let game = &self.game.0;
        let rs = &game.ruleset;
        let p = self.active;
        let me = &self.players[p];
        let ctx = self.ctx();
        let mut out = Vec::new();
        // Past the per-turn action cap only ending the phase is left.
        let allowed: &[usize] = if self.actions_this_turn >= rs.max_actions_per_turn { &[] } else { &rs.phases[self.phase].allow };
        for &action_index in allowed {
            match &rs.actions[action_index] {
                ActionDef::Play { from, pay, cost_stat, .. } => {
                    for c in me.zones[*from].iter() {
                        let def = &game.cards[c.def];
                        if !def.needs.is_empty() {
                            continue;
                        }
                        if def.is_response_only() {
                            continue; // can only be played in a response window
                        }
                        if !me.rules.is_empty() && !ctx.may_play(p, *from, c, None) {
                            continue; // a rule of the player forbids playing it
                        }
                        let kind = &rs.kinds[def.kind];
                        if !can_pay(me, *pay, (ctx.stat(p, *from, c, *cost_stat) - ctx.next_play_reduction(p, *from, c)).max(0)) {
                            continue;
                        }
                        if let Some(cap) = rs.zones[kind.play_to].capacity {
                            // A full board refuses the card unless the ruleset lets the player replace a unit.
                            let replaceable = rs.replace_on_play.is_some() && rs.replace_zones.contains(&kind.play_to);
                            if kind.play_to != *from && me.zones[kind.play_to].len() as u32 >= cap && !replaceable {
                                continue;
                            }
                        }
                        out.push(Choice::Play { action: action_index, card: c.handle });
                    }
                }
                ActionDef::Attach { pool, max_per_unit, rules, .. } => {
                    // Identical pool cards are interchangeable: only the first of each is offered.
                    let mut seen: Vec<usize> = Vec::new();
                    for pc in me.zones[*pool].iter() {
                        if rules.from_ready && pc.rested {
                            continue;
                        }
                        if seen.contains(&pc.def) {
                            continue;
                        }
                        seen.push(pc.def);
                        for uz in ctx.fighter_zones() {
                            for u in me.zones[uz].iter() {
                                if (u.attached.len() as u32) < *max_per_unit {
                                    out.push(Choice::Attach { action: action_index, card: pc.handle, target: u.handle });
                                }
                            }
                        }
                    }
                }
                ActionDef::Attack { rules, .. } => {
                    if !self.may_attack_now(p) {
                        continue;
                    }
                    // The things that may be attacked do not depend on the attacker: work them out once, each with its kind
                    // (0: a player or a leader, 1: a board unit the target filter allows, 2: a board unit only an attacker that
                    // may attack any unit can attack).
                    let mut targets: Vec<(AttackTarget, u8)> = Vec::new();
                    for &o in &self.opponents(p) {
                        if rules.target_player {
                            targets.push((AttackTarget::Player { seat: o }, 0));
                        }
                        for d in self.players[o].zones[rs.roles.board].iter() {
                            if ctx.has_flag(o, rs.roles.board, d, FlagMeaning::CannotBeTargeted) {
                                crate::cov::hit("status-cannot-be-targeted");
                                continue;
                            }
                            let refused = rules.target_filter.as_ref().is_some_and(|f| !ctx.matches(o, rs.roles.board, d, f));
                            targets.push((AttackTarget::Unit { card: d.handle }, if refused { 2 } else { 1 }));
                        }
                        if let (Some(lz), true) = (rs.roles.primary_unit, rules.target_primary_unit) {
                            for d in self.players[o].zones[lz].iter() {
                                if ctx.has_flag(o, lz, d, FlagMeaning::CannotBeTargeted) {
                                    crate::cov::hit("status-cannot-be-targeted");
                                    continue;
                                }
                                targets.push((AttackTarget::Unit { card: d.handle }, 0));
                            }
                        }
                    }
                    for az in ctx.fighter_zones() {
                        for c in me.zones[az].iter() {
                            if c.rested || !game.cards[c.def].needs.is_empty() {
                                continue;
                            }
                            if ctx.has_flag(p, az, c, FlagMeaning::CannotAttack) {
                                crate::cov::hit("status-cannot-attack");
                                continue;
                            }
                            // attacking rests the attacker (7-1-1-1): a unit that cannot be rested cannot declare an attack (1-3-3)
                            if ctx.cannot_rest(p, az, c, false) {
                                crate::cov::hit("status-cannot-be-rested-attack");
                                continue;
                            }
                            // A unit that arrived this turn waits, unless it may attack at once, or may attack units at once (rules
                            // 3-7-4, 10-1-1, 10-1-6).
                            let fresh = rules.fresh_units_wait && az == rs.roles.board && c.entered == self.turn && !ctx.has_flag(p, az, c, FlagMeaning::Haste);
                            let units_only = fresh && ctx.has_flag(p, az, c, FlagMeaning::HasteUnits);
                            if fresh && !units_only {
                                continue;
                            }
                            if rules.attacker_filter.as_ref().is_some_and(|f| !ctx.matches(p, rs.roles.board, c, f)) {
                                continue;
                            }
                            // an attack that costs hand cards is offered only while the hand holds enough (open question 99)
                            if game.any_attack_cost && !self.can_pay_attack(&ctx, p, c) {
                                crate::cov::hit("attack-cost-unaffordable");
                                continue;
                            }
                            let any_unit = ctx.has_flag(p, az, c, FlagMeaning::AttackAnyUnit);
                            if units_only {
                                crate::cov::hit("attack-haste-units");
                            }
                            // continuous limits on what this unit may attack (rule 1-3-1)
                            let limits: Vec<&ActiveEffect> = if game.any_attack_limit {
                                ctx.active_effects().iter().filter(|e| e.c.attack.is_some() && ctx.target_reached(e.controller, e.src, e.c, p, az, c)).collect()
                            } else {
                                Vec::new()
                            };
                            // rules on the player for a while: "this Leader cannot attack ... during this turn" (rule 1-3-1)
                            let barred: Vec<&Filter> = me
                                .rules
                                .iter()
                                .filter_map(|r| match r.rule(&game) {
                                    PlayerRule::NoAttack { attacker, target } if attacker.has_zone(az) && ctx.matches(p, az, c, attacker) => Some(target),
                                    _ => None,
                                })
                                .collect();
                            let allowed = |target: &AttackTarget| -> bool {
                                let barred_hit = match target {
                                    AttackTarget::Unit { card } => barred.iter().any(|f| ctx.find(*card).is_some_and(|(o, z, i)| ctx.side_ok(p, o, f.side) && f.has_zone(z) && ctx.matches(o, z, &ctx.players[o].zones[z][i], f))),
                                    AttackTarget::Player { .. } => false,
                                };
                                if barred_hit {
                                    crate::cov::hit("player-rule-no-attack");
                                    return false;
                                }
                                let hits = |e: &ActiveEffect<'_>, f: &Filter| {
                                    match target {
                                        AttackTarget::Unit { card } => ctx.find(*card).is_some_and(|(o, z, i)| ctx.side_ok(e.controller, o, f.side) && f.has_zone(z) && ctx.matches(o, z, &ctx.players[o].zones[z][i], f)),
                                        AttackTarget::Player { .. } => false,
                                    }
                                };
                                limits.iter().all(|e| {
                                    let Some((only, filter)) = &e.c.attack else { return true };
                                    crate::cov::hit("attack-limit");
                                    if hits(e, filter) == *only {
                                        return true;
                                    }
                                    let Some((group, member)) = &e.c.attack_alternative else { return false };
                                    limits.iter().any(|other| {
                                        other.controller == e.controller && other.c.attack_alternative.as_ref().is_some_and(|(other_group, other_member)| {
                                            group == other_group && member != other_member
                                        }) && other.c.attack.as_ref().is_some_and(|(_, alternate)| hits(other, alternate))
                                    })
                                })
                            };
                            out.extend(
                                targets
                                    .iter()
                                    .filter(|(t, _)| allowed(t))
                                    .filter(|(_, k)| (*k == 1 || (*k == 2 && any_unit)) || (*k == 0 && !units_only))
                                    .map(|&(target, _)| Choice::Attack { action: action_index, attacker: c.handle, target }),
                            );
                            if any_unit && targets.iter().any(|(_, k)| *k == 2) {
                                crate::cov::hit("attack-any-unit");
                            }
                        }
                    }
                }
                ActionDef::Activate { .. } => {
                    for uz in ctx.unit_zones() {
                        for c in me.zones[uz].iter() {
                            let def = &game.cards[c.def];
                            if !def.needs.is_empty() || ctx.negated(c) {
                                continue;
                            }
                            for (ei, e) in def.effects.iter().enumerate() {
                                if e.trigger != Trigger::Activate
                                    || self.is_used(c.handle, c.def, ei)
                                    || !e.conditions.iter().all(|cd| ctx.cond_holds(p, Some(c.handle), cd))
                                    || !e.cost.as_ref().map_or(true, |k| self.can_pay_cost(p, k, Some(c.handle)))
                                {
                                    continue;
                                }
                                out.push(Choice::Activate { card: c.handle, effect: ei });
                            }
                        }
                    }
                }
            }
        }
        out.push(Choice::EndPhase);
        out
    }

    /// Has this once-per-turn ability (of the card `handle` of card definition `def`) been used already this turn?
    fn is_used(&self, handle: Handle, def: usize, effect: usize) -> bool {
        let d = &self.game.0.cards[def];
        let effect = d.effects[effect].once_slot;
        match d.effects[effect].once {
            None => false,
            Some(OnceScope::Card) => self.used.contains(&Used::Card(handle, effect)),
            Some(OnceScope::Name) => self.used.contains(&Used::Name(self.game.0.name_groups[def], effect)),
        }
    }

    /// Note a once-per-turn ability as used.
    fn mark_used(&mut self, handle: Handle, def: usize, effect: usize) {
        let d = &self.game.0.cards[def];
        if d.effects[effect].once_slot != effect {
            crate::cov::hit("once-group");
        }
        let effect = d.effects[effect].once_slot;
        match d.effects[effect].once {
            None => {}
            Some(OnceScope::Card) => self.used.push(Used::Card(handle, effect)),
            Some(OnceScope::Name) => self.used.push(Used::Name(self.game.0.name_groups[def], effect)),
        }
    }

    pub(crate) fn can_pay_cost(&self, p: usize, cost: &Cost, source: Option<Handle>) -> bool {
        can_pay_cost_in(&self.ctx(), p, cost, source)
    }

    /// Pay the parts of a cost that need no question (the discard part is asked for afterwards).
    fn pay_cost(&mut self, p: usize, cost: &Cost, source: Handle) {
        let first_reveal = self.cost_reveals.len();
        self.pay_cost_parts(p, cost, source);
        if self.cost_reveals.len() > first_reveal
            && !matches!(self.stack.last(), Some(Task::Effect(effect)) if effect.stage == 3)
            && !matches!(self.stack.last(), Some(Task::AttackPayment { .. }))
            && cost.question_parts().is_empty()
        {
            self.end_cost_reveals_from(first_reveal);
        }
    }

    fn pay_cost_parts(&mut self, p: usize, cost: &Cost, source: Handle) {
        match cost {
            Cost::Counter { counter, amount } => self.pay(p, Pay::Counter(*counter), *amount),
            Cost::Rest { zone, amount } => self.pay(p, Pay::Rest(*zone), *amount),
            Cost::Discard { .. } => {}
            Cost::BufferCards { from: BufferEnd::Either, .. } => {}
            Cost::ReturnChosen { .. } => {}
            Cost::RestSelf => {
                crate::cov::hit("cost-tire-self");
                if let Some((o, z, i)) = self.locate(source) {
                    self.set_rested(o, z, i);
                }
            }
            Cost::ReturnAttached { amount } => {
                crate::cov::hit("cost-return-attached");
                self.return_to_resources(source, *amount as u32)
            }
            Cost::ReturnResources { amount } => {
                crate::cov::hit("cost-return-resources");
                self.return_resources_anywhere(p, *amount as u32);
            }
            Cost::MoveSelf { to, top, .. } => {
                crate::cov::hit("cost-move-self");
                let primary_unit = self.game.0.ruleset.roles.primary_unit;
                if let Some((o, z, i)) = self.locate(source) {
                    if o == p && self.ctx().is_unit_zone(z) && Some(z) != primary_unit {
                        let private_batch = match self.stack.last() {
                            Some(Task::Effect(e)) => self.game.0.cards[e.def].effects[e.effect].cost.as_ref().is_some_and(|c| {
                                c.question_parts().iter().any(|c| matches!(c, Cost::Choose { block, order: true, .. }
                                    if matches!(**block, Block::Move { private: true, .. })))
                            }),
                            _ => false,
                        };
                        if private_batch && *to == self.game.0.ruleset.roles.library && !*top {
                            self.players[o].known_bottom.push(source);
                        }
                        self.move_card(o, z, i, source, *to, *top);
                    }
                }
            }
            Cost::BufferCards { count, from, to } => {
                crate::cov::hit("cost-life");
                for _ in 0..*count {
                    self.take_buffer_with_reveal(p, *from == BufferEnd::Bottom, *to, true);
                }
            }
            Cost::AllBufferCards { to, .. } => {
                crate::cov::hit("cost-life-all");
                if let Some(dz) = self.game.0.ruleset.damage_zone {
                    while !self.players[p].zones[dz].is_empty() {
                        self.take_buffer_with_reveal(p, false, *to, true);
                    }
                }
            }
            Cost::Mill { count } => {
                crate::cov::hit("cost-mill");
                let rs = &self.game.0.ruleset;
                let (lib, trash) = (rs.roles.library, rs.roles.trash);
                for _ in 0..*count {
                    if self.players[p].zones[lib].is_empty() {
                        break;
                    }
                    let c = self.take_from(p, lib, 0);
                    self.put_in(p, trash, c);
                }
            }
            Cost::ReturnActiveResources { amount } => {
                crate::cov::hit("cost-return-active-resources");
                let rs = &self.game.0.ruleset;
                let (Some(rz), Some(ActionDef::Attach { pool, .. })) = (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) else { return };
                let pool = *pool;
                let candidates: Vec<Handle> = self.players[p].zones[pool].iter().filter(|c| !c.rested).map(|c| c.handle).collect();
                let mut n = *amount;
                let mut k = 0;
                let mut first = None;
                let mut taken = Vec::new();
                while n > 0 && k < self.players[p].zones[pool].len() {
                    if !self.players[p].zones[pool][k].rested {
                        let c = self.players[p].zones[pool].remove(k);
                        first.get_or_insert((c.handle, c.def));
                        taken.push(c.handle);
                        self.put_in(p, rz, c);
                        n -= 1;
                    } else {
                        k += 1;
                    }
                }
                self.resources_returned(p, (*amount - n) as u32, first);
                self.note_resource_pick(p, p, PickKind::Return, candidates, taken);
            }
            // the player's choice of end is asked (`cost_step`)
            Cost::TurnBuffer { from: BufferEnd::Either, .. } => {}
            Cost::TurnBuffer { count, up, from } => {
                crate::cov::hit(if *up { "cost-turn-life-up" } else { "cost-turn-life-down" });
                if let Some(dz) = self.game.0.ruleset.damage_zone {
                    let len = self.players[p].zones[dz].len();
                    let n = (*count as usize).min(len);
                    let range = if *from == BufferEnd::Bottom { len - n..len } else { 0..n };
                    for index in range {
                        self.set_card_face(p, dz, index, *up);
                    }
                }
            }
            // Paid with questions, after the parts that need none (`step_effect`, stage 3).
            Cost::Choose { .. } | Cost::Either(_) | Cost::DetachChosen { .. } => {}
            Cost::Multi(v) => {
                crate::cov::hit("cost-multi");
                for c in v {
                    self.pay_cost_parts(p, c, source);
                }
            }
        }
    }

    /// Take the card `h` attached to one of `p`'s units off it (`None` if no unit of theirs holds it).
    fn take_attached(&mut self, p: usize, h: Handle) -> Option<CardInst> {
        for z in self.ctx().unit_zones().collect::<Vec<_>>() {
            for u in self.players[p].zones[z].iter_mut() {
                if let Some(k) = u.attached.iter().position(|a| a.handle == h) {
                    return Some(u.attached.remove(k));
                }
            }
        }
        None
    }

    /// Move the card `h` of `p`'s library to its end (the bottom); the player knows it is there.
    pub(crate) fn place_at_bottom(&mut self, p: usize, h: Handle) {
        let lib = self.game.0.ruleset.roles.library;
        let Some(i) = self.players[p].zones[lib].iter().position(|c| c.handle == h) else { return };
        if i + 1 != self.players[p].zones[lib].len() {
            self.set_setup_deck_changed(p, lib, true);
        }
        self.forget_effect_reveal(h);
        let mut c = self.players[p].zones[lib].remove(i);
        c.face_up = false;
        self.players[p].zones[lib].push(c);
        let ps = &mut self.players[p];
        ps.known_bottom.retain(|x| *x != h);
        ps.known_bottom.push(h);
        self.refresh_known(p);
    }

    /// Move the top (or, with `bottom`, the bottom) card of `p`'s damage zone to `to`, as a move by effect (a move between two
    /// secret zones reveals the card with `reveal_secret_moves`). No [Trigger] question: only damage asks one (rule 4-6-3).
    pub(crate) fn take_buffer(&mut self, p: usize, bottom: bool, to: usize) {
        self.take_buffer_with_reveal(p, bottom, to, false);
    }

    fn take_buffer_with_reveal(&mut self, p: usize, bottom: bool, to: usize, payment: bool) {
        let Some(dz) = self.game.0.ruleset.damage_zone else { return };
        let n = self.players[p].zones[dz].len();
        if n == 0 {
            return;
        }
        let c = self.take_from(p, dz, if bottom { n - 1 } else { 0 });
        self.put_moved_with_reveal(p, dz, to, c, false, payment);
    }

    /// Return `n` resource cards of player `p` to the resource deck: tired pool cards first, then ready ones, then the
    /// cards attached to units (the latest attached first, units in zone order).
    fn return_resources_anywhere(&mut self, p: usize, mut n: u32) {
        let rs = &self.game.0.ruleset;
        let (Some(rz), Some(ActionDef::Attach { pool, .. })) = (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) else { return };
        let pool = *pool;
        let classes: Vec<Vec<Handle>> = [true, false].iter().map(|&r| self.players[p].zones[pool].iter().filter(|c| c.rested == r).map(|c| c.handle).collect()).collect();
        let mut back: Vec<CardInst> = Vec::new();
        for want_rested in [true, false] {
            let mut k = 0;
            while n > 0 && k < self.players[p].zones[pool].len() {
                if self.players[p].zones[pool][k].rested == want_rested {
                    back.push(self.players[p].zones[pool].remove(k));
                    n -= 1;
                } else {
                    k += 1;
                }
            }
        }
        for z in 0..self.players[p].zones.len() {
            for u in 0..self.players[p].zones[z].len() {
                while n > 0 && !self.players[p].zones[z][u].attached.is_empty() {
                    back.push(self.players[p].zones[z][u].attached.pop().expect("checked non-empty"));
                    n -= 1;
                }
            }
        }
        let n = back.len() as u32;
        let first = back.first().map(|c| (c.handle, c.def));
        let returned: Vec<Handle> = back.iter().map(|c| c.handle).collect();
        for mut c in back {
            c.rested = false;
            self.put_in(p, rz, c);
        }
        self.resources_returned(p, n, first);
        for candidates in classes {
            let taken = candidates.iter().filter(|h| returned.contains(h)).copied().collect();
            self.note_resource_pick(p, p, PickKind::Return, candidates, taken);
        }
    }

    /// `n` resource cards of `p` went back from the field to the resource deck (`first`: one of them): `on-resources-returned`.
    fn resources_returned(&mut self, p: usize, n: u32, first: Option<(Handle, usize)>) {
        if let (true, Some((h, d))) = (n > 0, first) {
            self.fire_event_n(Trigger::OnResourcesReturned, p, h, d, false, n);
        }
    }

    /// Return the resource card `h` of player `p` (in the attach pool or attached to one of their units) to the resource deck, as
    /// rested is lost there (rule 3-1-6-1). No event: the caller fires one for all the cards it returned.
    fn return_one_resource(&mut self, p: usize, h: Handle) {
        let rs = &self.game.0.ruleset;
        let (Some(rz), Some(ActionDef::Attach { pool, .. })) = (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) else { return };
        let pool = *pool;
        let card = if let Some(k) = self.players[p].zones[pool].iter().position(|c| c.handle == h) {
            Some(self.players[p].zones[pool].remove(k))
        } else {
            self.players[p].zones.iter_mut().flat_map(|z| z.iter_mut()).find_map(|u| u.attached.iter().position(|c| c.handle == h).map(|k| u.attached.remove(k)))
        };
        if let Some(mut c) = card {
            c.rested = false;
            self.put_in(p, rz, c);
        }
    }

    /// The `n` cards a `return_chosen` cost part returned (they lie at the end of the resource deck): one `on-resources-returned`.
    fn returned_for_cost(&mut self, p: usize, n: u32) {
        if let Some(rz) = self.game.0.ruleset.roles.resource_deck {
            let first = self.players[p].zones[rz].last().map(|c| (c.handle, c.def));
            self.resources_returned(p, n, first);
        }
    }

    /// Send up to `count` of the cards attached to the unit `source` (the latest first) to the resource deck.
    fn return_to_resources(&mut self, source: Handle, count: u32) {
        let Some(rz) = self.game.0.ruleset.roles.resource_deck else { return };
        let Some((o, z, i)) = self.locate(source) else { return };
        let host = &mut self.players[o].zones[z][i];
        let keep = host.attached.len().saturating_sub(count as usize);
        // the latest given cards go first; the candidates are listed in that order
        let candidates: Vec<Handle> = host.attached.iter().rev().map(|c| c.handle).collect();
        let back: Vec<CardInst> = host.attached.drain(keep..).collect();
        let n = back.len() as u32;
        let first = back.first().map(|c| (c.handle, c.def));
        let taken: Vec<Handle> = back.iter().rev().map(|c| c.handle).collect();
        for mut c in back {
            c.rested = false;
            self.put_in(o, rz, c);
        }
        self.resources_returned(o, n, first);
        self.note_resource_pick(o, o, PickKind::Return, candidates, taken);
    }

    // ------------------------------------------------------------ apply

    /// Apply one choice. It must be in `legal_choices()`, otherwise nothing changes and
    /// an error is returned.
    pub fn apply(&mut self, choice: Choice) -> Result<(), GameError> {
        if self.result.is_some() {
            return Err(GameError::GameOver);
        }
        if !self.legal_choices().contains(&choice) {
            return Err(GameError::IllegalChoice);
        }
        self.history.push(choice);
        if let Some(f) = &mut self.family {
            f.apply(choice)?;
            self.sync_family();
            return Ok(());
        }
        self.steps = 0;
        match choice {
            Choice::Select { .. }
            | Choice::Answer { .. }
            | Choice::Pass
            | Choice::Redirect { .. }
            | Choice::Counter { .. }
            | Choice::CounterTo { .. }
            | Choice::Seat { .. }
            | Choice::Trigger { .. }
            | Choice::Mode { .. } => {
                let prompt = self.prompt.take().expect("answer without a question");
                let index = prompt.options.iter().position(|o| o.choice() == choice).expect("answer is one of the options");
                self.resolve_prompt(prompt, index);
            }
            Choice::EndPhase => self.next_phase(),
            Choice::Play { action, card } => {
                self.actions_this_turn += 1;
                self.do_play(action, card)
            }
            Choice::Attack { action, attacker, target } => {
                self.actions_this_turn += 1;
                let (owner, zone, index) = self.locate(attacker).expect("legal attack names a card");
                let ctx = self.ctx();
                let card = &self.players[owner].zones[zone][index];
                let legacy_discard = ctx.legacy_attack_discard(card);
                let flags = if ctx.game.any_attack_cost { ctx.typed_attack_flags(card) } else { Vec::new() };
                if flags.is_empty() && legacy_discard == 0 {
                    self.do_attack(action, attacker, target);
                } else {
                    crate::cov::hit("attack-cost-asked");
                    let target = match target {
                        AttackTarget::Player { seat } => TargetRef::Player(seat),
                        AttackTarget::Unit { card } => TargetRef::Unit(card),
                    };
                    if flags.is_empty() {
                        self.stack.push(Task::AttackCost { player: self.active, action, attacker, target, left: legacy_discard });
                    } else {
                        let cost = attack_payment_cost(&self.game.0, &flags, legacy_discard).expect("compiled attack cost");
                        self.stack.push(Task::AttackPayment { player: self.active, action, attacker, target, flags, legacy_discard, cursor: CostCursor::default() });
                        self.pay_cost(self.active, &cost, attacker);
                    }
                }
            }
            Choice::Attach { action, card, target } => {
                self.actions_this_turn += 1;
                self.do_attach(action, card, target)
            }
            Choice::Activate { card, effect } => {
                self.actions_this_turn += 1;
                self.do_activate(card, effect)
            }
        }
        self.advance();
        self.steps = 0;
        Ok(())
    }

    /// Count one task step of the action being applied. Past the ruleset's budget the game ends in a draw
    /// with the reason `loop` (the generic form of an infinite-loop draw rule).
    fn spend_step(&mut self) {
        self.steps = self.steps.saturating_add(1);
        if self.steps > self.game.0.ruleset.max_effect_steps {
            self.end_game(None, EndReason::Loop);
        }
    }

    fn do_play(&mut self, action: usize, card: Handle) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let ActionDef::Play { from, pay, cost_stat, .. } = rs.actions[action] else { return };
        let p = self.active;
        let pos = self.players[p].zones[from].iter().position(|c| c.handle == card).expect("legal play names a card in the zone");
        // The cost is read with continuous effects (cost reductions) from the card still in its zone, less a one-use reduction of a
        // player rule ("the next time you play ...", which this play uses up).
        let cost = self.ctx().stat(p, from, &self.players[p].zones[from][pos], cost_stat);
        let cost = (cost - self.ctx().next_play_reduction(p, from, &self.players[p].zones[from][pos])).max(0);
        if cost < game.cards[self.players[p].zones[from][pos].def].stats[cost_stat] {
            crate::cov::hit("cost-reduction");
        }
        self.use_next_play_rules(p, from, card);
        self.pay(p, pay, cost);
        self.begin_enter(p, card, Some(action), true, false);
    }

    /// The card `card` of player `p`'s zone `from` is being played: their `next-play-cost` rules that match it are used up.
    fn use_next_play_rules(&mut self, p: usize, from: usize, card: Handle) {
        if self.players[p].rules.is_empty() {
            return;
        }
        let Some(pos) = self.players[p].zones[from].iter().position(|c| c.handle == card) else { return };
        let game = self.game.0.clone();
        let used: Vec<bool> = {
            let ctx = self.ctx();
            let inst = &self.players[p].zones[from][pos];
            self.players[p]
                .rules
                .iter()
                .map(|r| matches!(r.rule(&game), PlayerRule::NextPlayCost { filter, .. } if filter.has_zone(from) && filter.kind_ok(game.cards[inst.def].kind) && ctx.matches_with_any_zone(p, from, inst, filter)))
                .collect()
        };
        if used.iter().any(|&u| u) {
            crate::cov::hit("next-play-cost-used");
            let mut k = 0;
            self.players[p].rules.retain(|_| {
                let keep = !used[k];
                k += 1;
                keep
            });
        }
    }

    /// Would playing this card to the board find it full, with a replacement rule to apply?
    fn needs_replace(&self, p: usize, card: Handle) -> bool {
        let rs = &self.game.0.ruleset;
        if rs.replace_on_play.is_none() {
            return false;
        }
        let Some((o, z, i)) = self.locate(card) else { return false };
        let kind = &rs.kinds[self.game.0.cards[self.players[o].zones[z][i].def].kind];
        if o != p || z == kind.play_to || !rs.replace_zones.contains(&kind.play_to) {
            return false;
        }
        rs.zones[kind.play_to].capacity.is_some_and(|cap| self.players[p].zones[kind.play_to].len() as u64 >= cap as u64)
    }

    /// Start a card's entry into play: at once, or after the player has chosen a unit to replace.
    pub(crate) fn begin_enter(&mut self, p: usize, card: Handle, action: Option<usize>, fire_play: bool, rested: bool) {
        self.begin_groupable_entry(p, card, action, fire_play, rested, false);
    }

    fn ensure_entry_batch(&mut self, join_previous: bool) {
        let before_effect = self.stack.len() - 1;
        if !join_previous || before_effect == 0 || !matches!(self.stack[before_effect - 1], Task::EntryTriggers(_)) {
            self.stack.insert(before_effect, Task::EntryTriggers(Vec::new()));
        }
    }

    fn begin_groupable_entry(&mut self, p: usize, card: Handle, action: Option<usize>, fire_play: bool, rested: bool, grouped: bool) {
        if self.needs_replace(p, card) {
            self.stack.push(Task::Enter { player: p, card, action, fire_play, rested, grouped });
        } else {
            self.finish_enter(p, card, action, fire_play, rested, grouped);
        }
    }

    /// The card enters play: entry rules, the windows of the play action, `on-play`, `on-card-played`.
    fn finish_enter(&mut self, p: usize, card: Handle, action: Option<usize>, fire_play: bool, rested: bool, grouped: bool) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let Some((o, z, i)) = self.locate(card) else { return };
        if o != p {
            return;
        }
        let from_zone = z;
        let mut inst = self.take_from(p, z, i);
        inst.clear_temp();
        let kind = &rs.kinds[game.cards[inst.def].kind];
        inst.rested = kind.enters_rested;
        let (handle, di) = (inst.handle, inst.def);
        let to = kind.play_to;
        // a continuous rule of the player: "Your Character cards are played rested" (rules 3-7-5, 1-3-1: the text takes precedence)
        let rested = rested
            || (self.game.0.any_play_rested && {
                let ctx = self.ctx();
                ctx.active_effects().iter().any(|e| e.controller == p && e.c.play_rested.as_ref().is_some_and(|f| f.matches_def(&game, di)))
            });
        self.put_in(p, to, inst);
        // Played rested by an effect (rules 3-7-5, 3-8-4: active "unless otherwise specified").
        if rested && rs.zones[to].restable {
            crate::cov::hit("play-rested");
            if let Some(c) = self.players[p].zones[to].iter_mut().find(|c| c.handle == handle) {
                c.rested = true;
            }
        }
        if let Some(a) = action {
            self.open_windows(a, p, None);
        }
        // A one-shot card used from the hand (an Event, 8-5-2): what its use sets off waits until its effect has resolved (8-6-3),
        // so those reactions go on the queue first, under the card's own effect.
        if action.is_some() && !self.ctx().is_unit_zone(to) {
            self.mark_turn(p, MarkKind::Activated, di, None, p);
            self.fire_event(Trigger::OnCardActivated, p, handle, di, false);
            self.flush_queued();
        }
        let queued_before_entry = self.queued.len();
        if fire_play {
            self.fire(Trigger::OnPlay, p, handle, di);
        }
        self.event_from = Some(from_zone);
        self.fire_event(Trigger::OnCardPlayed, p, handle, di, false);
        self.event_from = None;
        if grouped && let Some(Task::EntryTriggers(batch)) = self.stack.iter_mut().rev().find(|task| matches!(task, Task::EntryTriggers(_))) {
            batch.extend(self.queued.drain(queued_before_entry..));
        }
    }

    /// A block explicitly invokes an ability. Unlike an ordinary play action, no printed play cost is paid.
    fn invoke_effect(&mut self, player: usize, card: Handle, trigger: Trigger) {
        let game = self.game.0.clone();
        let roles = game.ruleset.roles;
        let Some((owner, zone, index)) = self.locate(card) else { return };
        if owner != player {
            return;
        }
        let inst = &self.players[owner].zones[zone][index];
        let def = inst.def;
        if trigger == Trigger::OnTaken {
            if zone != roles.hand || !inst.face_up {
                return;
            }
            self.mark_turn(player, MarkKind::Revealed, def, None, player);
        }
        if !game.cards[def].needs.is_empty() || (trigger == Trigger::OnTaken && self.ctx().trigger_negated(player, trigger)) {
            return;
        }
        if trigger == Trigger::OnPlay && zone == roles.hand {
            // Card activation from the hand (8-5-2). The one-shot card goes to the trash before carrying out its effect (8-4-2).
            let inst = self.take_from(player, zone, index);
            self.put_in(player, roles.trash, inst);
            self.mark_turn(player, MarkKind::Activated, def, None, player);
            self.fire_event(Trigger::OnCardActivated, player, card, def, false);
            self.flush_queued();
        }
        if trigger == Trigger::OnTaken {
            // This is an effect of a revealed hand card. The damage-only relocation rule (10-1-5-3) does not apply.
            let effects = &game.cards[def].effects;
            let eligible = |e: &Effect| e.trigger == trigger && (self.invoked_timing_negated(player, def, e) || (e.conditions.iter().all(|c| self.cond_holds(player, card, c))
                && e.cost.as_ref().is_none_or(|c| self.can_pay_cost(player, c, Some(card)))));
            let indices: Vec<usize> = effects.iter().enumerate().filter(|(_, e)| eligible(e)).map(|(i, _)| i).collect();
            if !indices.is_empty() {
                self.trigger_activated(player, card, def);
            }
            for effect in indices.into_iter().rev() {
                if self.invoked_timing_negated(player, def, &effects[effect]) {
                    continue;
                }
                let cost = effects[effect].cost.as_ref();
                let stage = if cost.is_some_and(|c| !c.question_parts().is_empty()) { 3 } else { 2 };
                self.stack.push(Task::Effect(EffectTask { player, source: card, def, effect, stage, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
                if let Some(cost) = cost {
                    self.pay_cost(player, cost, card);
                }
            }
        } else {
            for (effect, e) in game.cards[def].effects.iter().enumerate().rev() {
                if e.trigger == trigger {
                    self.stack.push(Task::Effect(EffectTask { player, source: card, def, effect, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
                }
            }
        }
    }

    /// A taken card's [Trigger] is activated: `on-trigger-activated` reactions go on the queue now, under the [Trigger]'s own effect
    /// (rule 8-6-3: what activating an effect sets off waits until it has resolved).
    fn trigger_activated(&mut self, p: usize, h: Handle, def: usize) {
        if self.game.0.trigger_mask & Trigger::OnTriggerActivated.bit() != 0 {
            crate::cov::hit("event-trigger-activated");
            self.fire_event(Trigger::OnTriggerActivated, p, h, def, false);
            self.flush_queued();
        }
    }

    /// A card went from player `p`'s hand to their trash; by an effect or a cost (not by a rule), it is an `on-discarded` event.
    fn hand_trashed(&mut self, p: usize, h: Handle, def: usize) {
        if self.event_cause().is_some() {
            self.mark_turn(p, MarkKind::HandTrashed, def, None, p);
        }
        if self.game.0.trigger_mask & Trigger::OnDiscarded.bit() != 0 && self.event_cause().is_some() {
            crate::cov::hit("event-discarded");
            self.fire_event(Trigger::OnDiscarded, p, h, def, false);
        }
    }

    /// Send one of a player's units to the replace zone (a played card needs the room), without destroying it.
    fn send_away(&mut self, p: usize, unit: Handle, to: usize) {
        let Some((o, z, i)) = self.locate(unit) else { return };
        if o != p {
            return;
        }
        let silent = self.game.0.ruleset.replace_silent;
        let leaving = if silent { Vec::new() } else { self.departure_reactions(o, unit, self.players[o].zones[z][i].def, self.zone_with_room(o, to), false) };
        let mut inst = self.take_from(o, z, i);
        inst.rested = false;
        inst.clear_temp();
        let back = std::mem::take(&mut inst.attached);
        self.return_cards(o, back);
        self.put_in(o, to, inst);
        if silent {
            crate::cov::hit("replace-silent");
        } else {
            self.queued.extend(leaving);
        }
    }

    fn step_enter(&mut self) {
        let Some(Task::Enter { player, card, action, fire_play, rested, grouped }) = self.stack.last().cloned() else { return };
        if !self.alive[player] || self.locate(card).is_none() {
            self.stack.pop();
            return;
        }
        if !self.needs_replace(player, card) {
            self.stack.pop();
            self.finish_enter(player, card, action, fire_play, rested, grouped);
            return;
        }
        let Some((o, z, i)) = self.locate(card) else { return };
        if self.game.0.ruleset.scoped_reveals && self.game.0.ruleset.zones[z].visibility != Visibility::Public {
            self.players[o].zones[z][i].face_up = true;
        }
        let to = self.game.0.ruleset.kinds[self.game.0.cards[self.players[o].zones[z][i].def].kind].play_to;
        let options: Vec<Opt> = self.players[player].zones[to].iter().map(|c| Opt::Card(c.handle)).collect();
        let auto = options.len() == 1;
        self.offer(Prompt { player, purpose: Purpose::Replace, options, auto });
    }

    fn do_attach(&mut self, action: usize, card: Handle, target: Handle) {
        let ActionDef::Attach { pool, .. } = self.game.0.ruleset.actions[action] else { return };
        let p = self.active;
        let pos = self.players[p].zones[pool].iter().position(|c| c.handle == card).expect("legal attach names a pool card");
        let mut inst = self.players[p].zones[pool].remove(pos);
        // a given card is in another area now: what was on it ends (a status keeping it rested)
        inst.clear_temp();
        let host = self.players[p].zones.iter_mut().flatten().find(|c| c.handle == target).expect("legal attach names a unit");
        host.attached.push(inst);
        self.given(p, target);
    }

    /// Start an `activate` ability: pay its cost, note it as used, and queue the effect, which then runs
    /// its actions (starting it was the player's consent, so there is no further cost question).
    fn do_activate(&mut self, card: Handle, effect: usize) {
        let game = self.game.0.clone();
        let p = self.active;
        let (o, z, i) = self.locate(card).expect("legal activate names a unit");
        debug_assert_eq!(o, p);
        let def = self.players[o].zones[z][i].def;
        let mut stage = 2;
        // Used from the moment it is started (rule 10-2-13-5); marked before the cost is paid, since a cost may move the card
        // away (it is then a new card, 10-2-13-4).
        self.mark_used(card, def, effect);
        if game.cards[def].effects[effect].cost.as_ref().is_some_and(|c| !c.question_parts().is_empty()) {
            stage = 3;
        }
        crate::coverage::record(&game.cards[def].id, "effect", effect, "activate");
        // On the queue before its cost is paid, so what paying sets off is known to be caused by this effect (and waits for it).
        self.stack.push(Task::Effect(EffectTask { player: p, source: card, def, effect, stage, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
        if let Some(cost) = &game.cards[def].effects[effect].cost {
            self.pay_cost(p, cost, card);
        }
    }

    fn can_pay_attack(&self, ctx: &Ctx, player: usize, card: &CardInst) -> bool {
        let legacy_discard = ctx.legacy_attack_discard(card);
        let flags = ctx.typed_attack_flags(card);
        if flags.is_empty() {
            return legacy_discard as usize <= ctx.players[player].zones[ctx.game.ruleset.roles.hand].len();
        }
        let Some(Cost::Multi(parts)) = attack_payment_cost(ctx.game, &flags, legacy_discard) else { return false };
        let mut trial = self.clone();
        for part in parts.iter().filter(|part| !part.asks()) {
            if !trial.can_pay_cost(player, part, Some(card.handle)) {
                return false;
            }
            trial.pay_cost(player, part, card.handle);
        }
        parts.iter().filter(|part| part.asks()).all(|part| trial.can_pay_cost(player, part, Some(card.handle)))
    }

    fn continue_attack(&mut self, action: usize, attacker: Handle, target: TargetRef) {
        let ok = self.locate(attacker).is_some_and(|(owner, zone, _)| {
            owner == self.active && self.ctx().fighter_zones().any(|combat| combat == zone)
        }) && match target {
            TargetRef::Player(seat) => self.alive[seat],
            TargetRef::Unit(card) => self.locate(card).is_some_and(|(_, zone, _)| self.ctx().fighter_zones().any(|combat| combat == zone)),
        };
        if ok {
            let target = match target {
                TargetRef::Player(seat) => AttackTarget::Player { seat },
                TargetRef::Unit(card) => AttackTarget::Unit { card },
            };
            self.do_attack(action, attacker, target);
        }
    }

    fn do_attack(&mut self, action: usize, attacker: Handle, target: AttackTarget) {
        let p = self.active;
        let (o, z, i) = self.locate(attacker).expect("legal attack names a unit");
        self.set_rested(o, z, i);
        let a = &self.players[o].zones[z][i];
        let (handle, di) = (a.handle, a.def);
        let t = match target {
            AttackTarget::Player { seat } => TargetRef::Player(seat),
            AttackTarget::Unit { card } => TargetRef::Unit(card),
        };
        let held_blocker = self.target_held_blocker(action, t);
        self.stack.push(Task::Battle { player: p, source: handle, target: t, action, bonus: 0, redirects: 0, step: 0, held_blocker });
        let defender = match t {
            TargetRef::Player(seat) => Some(seat),
            TargetRef::Unit(h) => self.locate(h).map(|(o, _, _)| o),
        };
        self.open_windows(action, p, defender);
        // Queued first, so that with the fixed order it resolves after the attacker's own `on-attack` effects.
        self.fire_event(Trigger::OnOpponentAttack, p, handle, di, false);
        self.fire_event(Trigger::OnOwnAttack, p, handle, di, false);
        self.fire(Trigger::OnAttack, p, handle, di);
        if let TargetRef::Unit(h) = t {
            if let Some((o, z, i)) = self.locate(h) {
                let d = self.players[o].zones[z][i].def;
                self.fire_event(Trigger::OnAttacked, o, h, d, false);
            }
        }
    }

    /// Open the response windows that follow `action`, taken by `actor` (aimed at the seat
    /// `defender`, if any). They sit on the queue below the action's own triggers, so those
    /// resolve first, then the windows (the first declared first), then whatever is underneath.
    /// Whether `target` (a unit under attack) already has the [Blocker]-style flags a block window's redirect asks for, ignoring whether it is
    /// rested: it was a blocker when it was attacked, so it can never take the place of itself (CR 10-1-4-1).
    fn target_held_blocker(&self, action: usize, target: TargetRef) -> bool {
        let TargetRef::Unit(h) = target else { return false };
        let Some((owner, zone, idx)) = self.locate(h) else { return false };
        let ctx = self.ctx();
        let inst = &self.players[owner].zones[zone][idx];
        ctx.game.ruleset.windows.iter().filter(|w| w.after == action).filter_map(|w| w.redirect.as_ref()).any(|rd| {
            let mut filter = rd.filter.clone();
            filter.rested = None;
            filter.zones().any(|z| z == zone) && ctx.matches(owner, zone, inst, &filter)
        })
    }

    fn open_windows(&mut self, action: usize, actor: usize, defender: Option<usize>) {
        let game = self.game.0.clone();
        for (wi, w) in game.ruleset.windows.iter().enumerate().rev() {
            if w.after != action {
                continue;
            }
            if w.nested.is_some() {
                continue; // opened by a response, not by the action
            }
            let responders = match (w.responders, defender) {
                (Responders::Defender, Some(d)) => vec![d],
                (Responders::Actor, _) => vec![actor],
                _ => self.opponents(actor),
            };
            if !responders.is_empty() {
                self.stack.push(Task::Window { window: wi, actor, responders, pos: 0, passes: 0, depth: 0 });
            }
        }
    }

    /// Queue the effects of card `def` that match `trigger`; the first listed runs first.
    /// They wait in `queued` until the event is over (`flush_triggers`), so that their owner can
    /// be asked to order them when the ruleset says `trigger_order: choose`.
    fn fire(&mut self, trigger: Trigger, player: usize, source: Handle, def: usize) {
        let game = self.game.0.clone();
        let effects = &game.cards[def].effects;
        let cause = self.event_cause();
        // rule 8-2: a card whose effects are negated activates none
        if self.locate(source).is_some_and(|(o, z, i)| o == player && self.ctx().negated(&self.players[o].zones[z][i])) {
            crate::cov::hit("negated-trigger");
            return;
        }
        if self.ctx().trigger_negated_for(player, trigger, def) {
            crate::cov::hit("negated-trigger-rule");
            return;
        }
        for (i, e) in effects.iter().enumerate().rev() {
            if e.trigger == trigger {
                debug_assert!(trigger != Trigger::OnTaken, "on-taken effects go through a `Taken` task");
                if !by_ok(e.by, player, cause, &self.opponents(player)) || !self.by_card_ok(e, player) {
                    crate::cov::hit("by-stopped-a-trigger");
                    continue;
                }
                if e.once.is_some() && self.is_used(source, def, i) {
                    crate::cov::hit("once-limit-stopped-a-trigger");
                    continue;
                }
                self.queued.push(EffectTask { player, source, def, effect: i, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None });
            }
        }
    }

    /// Queue the effects of every unit that reacts to an event about the card `subject` (owned by `owner`,
    /// definition `sdef`): `on-card-played`, `on-leave`, `on-attacked`, `on-block`. An effect without a `when`
    /// filter reacts to its own card (for `on-card-played`: to any card its controller plays); with one it
    /// reacts to a subject on the filter's side whose printed data match it. A card that has just left play
    /// (`include_subject`) still reacts to its own leaving.
    fn fire_event(&mut self, trigger: Trigger, owner: usize, subject: Handle, sdef: usize, include_subject: bool) {
        self.fire_event_n(trigger, owner, subject, sdef, include_subject, 1);
    }

    /// The player whose effect (or cost) is causing what happens now: the controller of the effect being resolved, if any. Events
    /// of a battle, of damage or of rule processing have none.
    pub(crate) fn event_cause(&self) -> Option<usize> {
        // a card waiting for a replacement question is still leaving because of what is below it
        match self.stack.iter().rev().find(|t| !matches!(t, Task::Replace { .. } | Task::DestroyGroup { .. })) {
            Some(Task::Effect(e)) if e.stage >= 1 => Some(e.player),
            _ => None,
        }
    }

    /// Does the card whose effect causes the event match the effect's `by_card` (seen from the effect's controller `q`)?
    fn by_card_ok(&self, e: &Effect, q: usize) -> bool {
        let Some(f) = &e.by_card else { return true };
        crate::cov::hit("by-card");
        self.event_cause_card().is_some_and(|(p, d, timing)| (!e.exclude_taken_cause || timing != Trigger::OnTaken)
            && self.ctx().side_ok(q, p, f.side) && f.matches_def(&self.game.0, d))
    }

    /// `fire_event` for an event about `count` cards at once (`min_count`).
    fn fire_event_n(&mut self, trigger: Trigger, owner: usize, subject: Handle, sdef: usize, include_subject: bool, count: u32) {
        let found = self.event_tasks(trigger, owner, subject, sdef, include_subject, count, None);
        self.queued.extend(found);
    }

    fn departure_reactions(&self, owner: usize, subject: Handle, def: usize, destination: usize, face_up: bool) -> Vec<EffectTask> {
        self.event_tasks(Trigger::OnLeave, owner, subject, def, false, 1, Some((destination, face_up)))
    }

    fn event_tasks(&self, trigger: Trigger, owner: usize, subject: Handle, sdef: usize, include_subject: bool, count: u32, departure: Option<(usize, bool)>) -> Vec<EffectTask> {
        if self.game.0.trigger_mask & trigger.bit() == 0 {
            return Vec::new();
        }
        let cause = self.event_cause();
        let game = self.game.0.clone();
        let mut sources: Vec<(usize, Handle, usize)> = Vec::new();
        for q in 0..self.n_players() {
            if !self.alive[q] {
                continue;
            }
            for uz in self.ctx().unit_zones() {
                for c in &self.players[q].zones[uz] {
                    if game.cards[c.def].effects.iter().any(|e| e.trigger == trigger) && !self.ctx().negated(c) && !self.ctx().trigger_negated_for(q, trigger, c.def) {
                        sources.push((q, c.handle, c.def));
                    }
                }
            }
        }
        let own_move_allowed = !game.ruleset.self_move_trigger_public_destination
            || departure.is_none_or(|(zone, face_up)| {
                let destination = &game.ruleset.zones[zone];
                destination.visibility == Visibility::Public || (destination.damage.is_some_and(|buffer| buffer.face_up_open) && face_up)
            });
        if departure.is_some() && let Some(index) = sources.iter().position(|source| source.1 == subject) {
            let source = sources.remove(index);
            if own_move_allowed {
                sources.push(source);
            }
        }
        if include_subject && own_move_allowed && !sources.iter().any(|s| s.1 == subject) && game.cards[sdef].effects.iter().any(|e| e.trigger == trigger) && !self.ctx().trigger_negated_for(owner, trigger, sdef) {
            sources.push((owner, subject, sdef));
        }
        let mut found: Vec<EffectTask> = Vec::new();
        {
            let ctx = self.ctx();
            for (q, h, d) in sources {
                for (i, e) in game.cards[d].effects.iter().enumerate().rev() {
                    if e.trigger != trigger {
                        continue;
                    }
                    if trigger == Trigger::OnOpponentAttack && e.conditions.iter().any(|condition| {
                        matches!(condition, Cond::Attached { .. }) && !ctx.cond_holds(q, Some(h), condition)
                    }) {
                        continue;
                    }
                    let ok = match &e.when {
                        None => match trigger {
                            Trigger::OnTriggerActivated => true,
                            Trigger::OnCardPlayed | Trigger::OnResourcesReturned | Trigger::OnCardActivated | Trigger::OnDiscarded => q == owner,
                            Trigger::OnCardDestroyed => q == owner,
                            Trigger::OnBufferLeft | Trigger::OnOwnAttack | Trigger::OnDamaged | Trigger::OnDamageDealt | Trigger::OnDraw | Trigger::OnBufferEmpty => q == owner,
                            Trigger::OnOpponentAttack => ctx.side_ok(q, owner, Side::Opponent),
                            _ => h == subject && own_move_allowed,
                        },
                        Some(f) => ctx.side_ok(q, owner, f.side) && if matches!(trigger, Trigger::OnCardDestroyed | Trigger::OnLeave) {
                            (trigger != Trigger::OnLeave || h != subject) && self.locate(subject).is_some_and(|(owner, zone, index)| {
                                ctx.matches(owner, zone, &self.players[owner].zones[zone][index], f)
                            })
                        } else {
                            f.matches_def(&game, sdef)
                        },
                    };
                    // `on-leave` with `to`: the destination; characteristics are read before leaving play.
                    let zone_ok = match trigger {
                        Trigger::OnLeave => e.from.is_none() || departure.map(|(zone, _)| zone) == e.from,
                        _ => e.from.is_none() || e.from == self.event_from,
                    };
                    let ok = ok && count >= e.min_count && by_ok(e.by, q, cause, &ctx.opponents(q)) && self.by_card_ok(e, q) && zone_ok;
                    if ok && e.once.is_some() && self.is_used(h, d, i) {
                        crate::cov::hit("once-limit-stopped-a-trigger");
                    }
                    if ok && !(e.once.is_some() && self.is_used(h, d, i)) {
                        if e.when.is_some() {
                            crate::cov::hit("when-filter");
                        }
                        // a played card is "that Character" for the reaction ("... that Character gains [Rush]")
                        let chosen = (trigger == Trigger::OnCardPlayed && h != subject && e.actions.iter().any(|b| b.refers_to_that_card())).then_some(subject);
                        found.push(EffectTask { player: q, source: h, def: d, effect: i, stage: 0, action: 0, sub: 0, chosen, number: None, expiry_group: None });
                    }
                }
            }
        }
        found
    }

    /// Queue the start-of-turn or end-of-turn effects of every unit: the `own` trigger for the units of the
    /// player whose turn it is, the `other` trigger for everyone else's units. The active player's units come first.
    fn fire_turn(&mut self, own: Trigger, other: Trigger) {
        if self.game.0.trigger_mask & (own.bit() | other.bit()) == 0 {
            return;
        }
        let game = self.game.0.clone();
        let active = self.active;
        let mut found: Vec<EffectTask> = Vec::new();
        for q in self.each_player(active) {
            let want = if q == active { own } else { other };
            for uz in self.ctx().unit_zones() {
                for c in &self.players[q].zones[uz] {
                    if self.ctx().negated(c) || self.ctx().trigger_negated(q, want) {
                        continue;
                    }
                    for (i, e) in game.cards[c.def].effects.iter().enumerate().rev() {
                        if e.trigger == want && e.once.is_some() && self.is_used(c.handle, c.def, i) {
                            crate::cov::hit("once-limit-stopped-a-trigger");
                        }
                        if e.trigger == want && !(e.once.is_some() && self.is_used(c.handle, c.def, i)) {
                            found.push(EffectTask { player: q, source: c.handle, def: c.def, effect: i, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None });
                        }
                    }
                }
            }
        }
        self.queued.extend(found);
    }

    /// Put the triggers of the finished event on the queue. With `trigger_order: fixed` they go
    /// on in the order they were queued (the last queued resolves first). With `choose`, a
    /// player with two or more of them gets one `Order` task, at the place of their first one;
    /// other players' single triggers keep the fixed order.
    fn flush_triggers(&mut self) {
        let before_taken = if self.game.0.ruleset.dealer_reactions_before_taken && !self.queued_taken.is_empty() {
            let game = &self.game.0;
            let (dealer, others) = std::mem::take(&mut self.queued).into_iter().partition(|task: &EffectTask| {
                matches!(game.cards[task.def].effects[task.effect].trigger, Trigger::OnHit | Trigger::OnDamageDealt)
            });
            self.queued = others;
            dealer
        } else {
            Vec::new()
        };
        // 8-6-2: a taken-card effect suspends damage. Watchers from the damage and the taken-card effect wait together.
        let group_taken = !self.queued_taken.is_empty() && self.game.0.ruleset.wait_for_effect && self.game.0.ruleset.trigger_order == TriggerOrder::Choose;
        let private_check = self.damage_rule().is_some_and(|rule| rule.check_in.is_some());
        if !self.queued.is_empty() || group_taken && private_check {
            if let Some(Task::DamageTriggers(batch)) = self.stack.iter_mut().rev().find(|task| matches!(task, Task::DamageTriggers(_))) {
                batch.append(&mut self.queued);
            } else if group_taken {
                self.stack.push(Task::DamageTriggers(std::mem::take(&mut self.queued)));
            } else {
                self.flush_queued();
            }
        }
        // Taken cards go above the ordinary watchers, in the order they were taken.
        let taken = std::mem::take(&mut self.queued_taken);
        // The rest of a damage dealt one point at a time waits just below the question about the card its last point took,
        // and above the effects the damage set off (they wait until all of it is dealt, rule 8-6-2).
        if let Some((player, left, discard_damage_cards, was_empty)) = self.queued_damage.take() {
            self.stack.push(Task::Damage { player, left, discard_damage_cards, was_empty });
        }
        self.stack.extend(taken.into_iter().rev().map(|(player, source, def)| Task::Taken { player, source, def }));
        self.flush_ordered(before_taken);
    }

    fn flush_queued(&mut self) {
        if self.queued.is_empty() {
            return;
        }
        let queued = std::mem::take(&mut self.queued);
        let q = self.prioritize_triggers(queued);
        // Rules 8-6-3, 8-6-1, 8-6-1-1: what an effect sets off while it resolves waits until it has resolved, and until the
        // triggered effects already waiting to start have resolved too. Those tasks are put below them instead of on top.
        let at = self.wait_index();
        if at < self.stack.len() {
            crate::cov::hit("triggers-wait-for-effect");
            let above = self.stack.split_off(at);
            self.flush_ordered(q);
            self.stack.extend(above);
            return;
        }
        self.flush_ordered(q);
    }

    fn prioritize_triggers(&self, queued: Vec<EffectTask>) -> Vec<EffectTask> {
        if self.game.0.ruleset.trigger_priority == TriggerPriority::TurnPlayerFirst
            && queued.iter().any(|task| task.player != self.active) && queued.iter().any(|task| task.player == self.active)
        {
            crate::cov::hit("trigger-turn-player-first");
            let (mine, others): (Vec<_>, Vec<_>) = queued.into_iter().partition(|task| task.player == self.active);
            others.into_iter().chain(mine).collect()
        } else {
            queued
        }
    }

    /// Where triggers queued now go on the stack: on top, or (ruleset `wait_for_effect`) below an effect that has started to
    /// resolve and below the triggered effects (and ordering tasks) waiting right beneath it.
    fn wait_index(&self) -> usize {
        let len = self.stack.len();
        if !self.game.0.ruleset.wait_for_effect {
            return len;
        }
        match self.stack.last() {
            Some(Task::Effect(e)) if e.stage >= 1 => {}
            Some(Task::Enter { action: None, .. } | Task::Replace { .. } | Task::DestroyGroup { .. } | Task::EntryTriggers(_)) => {}
            _ => return len,
        }
        let mut at = len - 1;
        // The rest of a damage being dealt is part of the damage processing the effect suspended (8-6-2-1): what the effect sets
        // off waits below it too (8-6-2).
        while at > 0 && matches!(&self.stack[at - 1], Task::Effect(_) | Task::Order { .. } | Task::Damage { .. } | Task::FinishTaken { .. } | Task::ClearReveals(_) | Task::Enter { action: None, .. } | Task::Replace { .. } | Task::DestroyGroup { .. } | Task::EntryTriggers(_)) {
            at -= 1;
        }
        at
    }

    /// Push queued triggers (already in priority order) on the stack, with an ordering task per player when the ruleset asks.
    fn flush_ordered(&mut self, q: Vec<EffectTask>) {
        if self.game.0.ruleset.trigger_order == TriggerOrder::Fixed {
            self.stack.extend(q.into_iter().map(Task::Effect));
            return;
        }
        let mut ordered: Vec<usize> = Vec::new();
        for t in &q {
            let p = t.player;
            if q.iter().filter(|x| x.player == p).count() >= 2 && self.alive[p] {
                if !ordered.contains(&p) {
                    ordered.push(p);
                    // Offered in the order they would resolve in the fixed rule (last queued first).
                    let rest: Vec<EffectTask> = q.iter().rev().filter(|x| x.player == p).copied().collect();
                    self.stack.push(Task::Order { player: p, chosen: Vec::new(), rest });
                }
            } else {
                self.stack.push(Task::Effect(*t));
            }
        }
    }

    /// The replacement effects that could apply now if the card `target` of `owner` left the field (`leaving`), in the order they
    /// are offered (rule 8-1-3-4-2: the card's own first, then those of the owner's other cards on the field, then the rules on its
    /// owner): (card definition, `Some(effect)` of a card effect or `None` for a player rule, the card whose effect it is). Only those
    /// that can be carried out are listed (8-1-3-4-5: a hand card to trash; a cost that can be paid). A cost whose payment depends on
    /// cards the opponent cannot see (a hand card of some type) is listed whenever it is otherwise possible, so that the question
    /// shows nothing; saying yes to it when it cannot be paid is declining it.
    fn replacements(&self, owner: usize, target: Handle, leaving: Leaving) -> Vec<Replacement> {
        let game = self.game.0.clone();
        let mut out = Vec::new();
        let Some((o, z, i)) = self.locate(target) else { return out };
        if o != owner || !self.ctx().is_unit_zone(z) {
            return out;
        }
        let hand_empty = self.players[o].zones[game.ruleset.roles.hand].is_empty();
        let inst = &self.players[o].zones[z][i];
        let damage = matches!(leaving, Leaving::Damage { .. });
        let mask = Trigger::InsteadOfDestroy.bit() | Trigger::InsteadOfDestroyInBattle.bit() | Trigger::InsteadOfLeave.bit() | Trigger::InsteadOfRest.bit() | Trigger::InsteadOfDamage.bit();
        if game.trigger_mask & mask != 0 {
            let cause = self.event_cause();
            let mut watchers: Vec<(usize, usize)> = vec![(z, i)];
            for uz in self.ctx().unit_zones() {
                for k in 0..self.players[o].zones[uz].len() {
                    if (uz, k) != (z, i) {
                        watchers.push((uz, k));
                    }
                }
            }
            for (wz, wi) in watchers {
                let w = &self.players[o].zones[wz][wi];
                let wdef = &game.cards[w.def];
                if !wdef.needs.is_empty() || self.ctx().negated(w) {
                    continue;
                }
                for (ei, e) in wdef.effects.iter().enumerate() {
                    // the effect's event (and the second event of a two-event replacement, each with its own `by`)
                    let opps = self.opponents(o);
                    let event = (e.trigger.replaces(leaving) && by_ok(e.by, o, cause, &opps)) || e.or_event.is_some_and(|(t, b)| t.replaces(leaving) && by_ok(b, o, cause, &opps));
                    if !event {
                        continue;
                    }
                    let watches = match &e.when {
                        // damage to the effect's controller; otherwise the effect's own card
                        None => damage || w.handle == target,
                        Some(f) => !(f.exclude_source && w.handle == target) && f.kind_ok(game.cards[inst.def].kind) && self.ctx().matches_with_any_zone(o, z, inst, f),
                    };
                    if !watches
                        || !self.by_card_ok(e, o)
                        || (e.once.is_some() && self.is_used(w.handle, w.def, ei))
                        || !e.conditions.iter().all(|c| self.cond_holds(o, w.handle, c))
                    {
                        continue;
                    }
                    let possible = if e.replace_short() {
                        !hand_empty
                    } else {
                        self.replacement_actions_possible(o, w.handle, e)
                            && e.cost.as_ref().is_none_or(|c| self.can_pay_cost(o, c, Some(w.handle)) || cost_hides(&game, c))
                    };
                    if possible {
                        out.push((w.def, Some(ei), w.handle));
                    }
                }
            }
        }
        if !hand_empty && !damage && leaving != Leaving::Rest {
            for r in &self.players[o].rules {
                if let PlayerRule::Replace { instead_of, filter, .. } = r.rule(&game) {
                    let matches = r.eligible.as_ref().map_or_else(|| filter.kind_ok(game.cards[inst.def].kind) && self.ctx().matches_with_any_zone(o, z, inst, filter), |eligible| eligible.contains(&target));
                    if instead_of.replaces(leaving) && matches {
                        out.push((r.def, None, target));
                    }
                }
            }
        }
        out
    }

    fn replacement_actions_possible(&self, player: usize, source: Handle, effect: &Effect) -> bool {
        let Some(block @ Block::SetRest { sel, rested: true }) = effect.actions.first() else { return true };
        let Some(pick) = sel.pick.filter(|pick| pick.min > 0) else { return true };
        if sel.filter.zones().any(|zone| self.game.0.ruleset.zones[zone].visibility != Visibility::Public) {
            return true;
        }
        self.ctx().with_picked(&[]).candidates_for(player, sel, block, Some(source)).len() >= pick.min as usize
    }

    fn replacement_offer(&self, owner: usize, target: Handle, leaving: Leaving, tried: u32) -> Option<Replacement> {
        let parent = if matches!(self.stack.last(), Some(Task::Replace { .. })) {
            self.stack.len().checked_sub(2).and_then(|index| self.stack.get(index))
        } else {
            self.stack.last()
        };
        if let Some(Task::DestroyGroup { protection, .. }) = parent {
            if !protection.affected.is_empty() {
                return protection.offered.last().map(|&(_, offer)| offer);
            }
        }
        self.replacements(owner, target, leaving).get(tried as usize).copied()
    }

    fn finish_group_protection(&mut self, applied: bool) -> bool {
        let Some(Task::DestroyGroup { remaining, protection, .. }) = self.stack.last_mut() else { return false };
        if protection.affected.is_empty() {
            return false;
        }
        if applied {
            remaining.retain(|(_, target)| !protection.affected.contains(target));
        }
        protection.affected.clear();
        true
    }

    /// Ask the owner about the replacement effect after the `tried` ones, if there is one (true: the card waits for the answer).
    fn ask_replacement(&mut self, owner: usize, target: Handle, leaving: Leaving, tried: u32) -> bool {
        if self.replacements(owner, target, leaving).len() > tried as usize {
            crate::cov::hit("replacement-asked");
            let order = (tried == 0).then(ReplacementProgress::default);
            self.stack.push(Task::Replace { player: owner, target, leaving, tried, payment: false, applying: false, order });
            return true;
        }
        false
    }

    fn continue_replacement(&mut self, player: usize, target: Handle, leaving: Leaving, tried: u32, payment: bool, order: Option<ReplacementProgress>) {
        crate::cov::hit("replacement-declined");
        if self.finish_group_protection(false) {
            return;
        }
        if let Some(mut progress) = order {
            if let Some(chosen) = progress.selected.take() {
                progress.declined.push(chosen);
            }
            self.stack.push(Task::Replace { player, target, leaving, tried: 0, payment, applying: false, order: Some(progress) });
        } else if self.ask_replacement(player, target, leaving, tried + 1) {
            self.flag_replacement_payment(payment);
        } else if let Some(Task::DestroyGroup { confirmed, .. }) = self.stack.last_mut() {
            confirmed.push((player, target));
        } else {
            self.leave_now(player, target, leaving);
            if payment {
                self.record_cost_bottom(target, leaving);
            }
        }
    }

    fn flag_replacement_payment(&mut self, is_payment: bool) {
        if let Some(Task::Replace { payment, .. }) = self.stack.last_mut() {
            *payment = is_payment;
        }
    }

    fn fail_cost(&mut self) {
        crate::cov::hit("cost-could-not-be-finished");
        self.stack.pop();
        self.end_cost_reveals();
        self.end_reveals();
        if matches!(self.stack.last(), Some(Task::Replace { applying: true, .. })) {
            let Some(Task::Replace { player, target, leaving, tried, payment, order, .. }) = self.stack.pop() else { unreachable!() };
            self.continue_replacement(player, target, leaving, tried, payment, order);
        }
    }

    fn record_cost_bottom(&mut self, target: Handle, leaving: Leaving) {
        let library = self.game.0.ruleset.roles.library;
        if matches!(leaving, Leaving::Move { to, top: false, .. } if to == library) {
            if let Some((owner, _, _)) = self.locate(target).filter(|&(_, zone, _)| zone == library) {
                if self.players[owner].known_bottom.last() != Some(&target) {
                    self.players[owner].known_bottom.push(target);
                }
                self.refresh_known(owner);
            }
        }
    }

    /// The card leaves the field now (no replacement effect is applied).
    fn leave_now(&mut self, owner: usize, target: Handle, leaving: Leaving) {
        match leaving {
            Leaving::DestroyedByEffect => self.destroy(owner, target),
            Leaving::DestroyedInBattle => {
                self.destroy(owner, target);
                self.fire_opposing_destroy_trigger(target);
            }
            Leaving::Move { to, top, face_up, private, reveal } => {
                if let Some((o, z, i)) = self.locate(target) {
                    if o == owner && self.ctx().is_unit_zone(z) {
                        self.move_selected(o, z, i, target, to, top, face_up, private, reveal);
                    }
                }
            }
            Leaving::Rest => {
                if let Some((o, z, i)) = self.locate(target) {
                    if o == owner && self.ctx().is_unit_zone(z) {
                        self.set_rested(o, z, i);
                    }
                }
            }
            Leaving::Damage { n, discard_damage_cards, dealer, hit_by } => self.damage_now(owner, n, discard_damage_cards, dealer, hit_by),
        }
    }

    /// K.O. a card (in battle or by an effect), unless a replacement effect of its owner may apply first (rule 8-1-3-4).
    fn try_destroy(&mut self, player: usize, handle: Handle, battle: bool) {
        let leaving = if battle { Leaving::DestroyedInBattle } else { Leaving::DestroyedByEffect };
        if !self.ask_replacement(player, handle, leaving, 0) {
            self.destroy(player, handle);
            if battle {
                self.fire_opposing_destroy_trigger(handle);
            }
        }
    }

    pub(crate) fn group_replacement_order(&self) -> Vec<GroupOffer> {
        let Some(Task::DestroyGroup { remaining, protection, .. }) = self.stack.last() else { return Vec::new() };
        let mut candidates: Vec<GroupOffer> = Vec::new();
        for &(player, target) in remaining.iter().rev() {
            for offer in self.replacements(player, target, Leaving::DestroyedByEffect) {
                if protection.offered.contains(&(player, offer)) {
                    continue;
                }
                let own = offer.1.is_some() && offer.2 == target;
                if let Some(existing) = candidates.iter_mut().find(|candidate| candidate.player == player && candidate.replacement == offer) {
                    if own && !existing.own {
                        existing.members.insert(0, target);
                    } else {
                        existing.members.push(target);
                    }
                    existing.own |= own;
                } else {
                    candidates.push(GroupOffer { player, replacement: offer, members: vec![target], own });
                }
            }
        }
        let own_first = candidates.iter().any(|candidate| candidate.own);
        let player = self.each_player(self.active).into_iter().find(|player| candidates.iter().any(|candidate| candidate.player == *player && candidate.own == own_first));
        candidates.retain(|candidate| Some(candidate.player) == player && candidate.own == own_first);
        candidates
    }

    fn single_replacement_order(&self, player: usize, target: Handle, leaving: Leaving, progress: &ReplacementProgress) -> Vec<Replacement> {
        let mut candidates = self.replacements(player, target, leaving);
        candidates.retain(|offer| !progress.declined.contains(offer));
        if candidates.iter().any(|offer| offer.1.is_some() && offer.2 == target) {
            candidates.retain(|offer| offer.1.is_some() && offer.2 == target);
        }
        candidates
    }

    pub(crate) fn replacement_order(&self) -> Option<(usize, Vec<Replacement>)> {
        if let Some(Task::Replace { player, target, leaving, order: Some(progress), applying: false, .. }) = self.stack.last()
            && progress.selected.is_none()
        {
            return Some((*player, self.single_replacement_order(*player, *target, *leaving, progress)));
        }
        let group = self.group_replacement_order();
        Some((group.first()?.player, group.into_iter().map(|offer| offer.replacement).collect()))
    }

    fn start_group_replacement(&mut self, candidate: GroupOffer) {
        let Some(Task::DestroyGroup { protection, .. }) = self.stack.last_mut() else { return };
        let GroupOffer { player, replacement, members, .. } = candidate;
        let target = members[0];
        protection.affected = members;
        protection.offered.push((player, replacement));
        crate::cov::hit("replacement-asked");
        self.stack.push(Task::Replace { player, target, leaving: Leaving::DestroyedByEffect, tried: 0, payment: false, applying: false, order: None });
    }

    fn resolve_destroy_group(&mut self, mut remaining: Vec<(usize, Handle)>, confirmed: Vec<(usize, Handle)>, protection: GroupProtection) {
        remaining.retain(|&(player, target)| self.locate(target).is_some_and(|(owner, zone, _)| owner == player && self.ctx().is_unit_zone(zone)));
        self.stack.push(Task::DestroyGroup { remaining, confirmed, protection });
        let mut candidates = self.group_replacement_order().into_iter();
        if let Some(candidate) = candidates.next() {
            if candidates.len() == 0 {
                self.start_group_replacement(candidate);
            } else {
                self.offer(Prompt { player: candidate.player, purpose: Purpose::ReplacementOrder, options: (0..=candidates.len()).map(Opt::Mode).collect(), auto: false });
            }
            return;
        }
        let Some(Task::DestroyGroup { remaining, confirmed, protection }) = self.stack.pop() else { unreachable!() };
        let destructions: Vec<_> = confirmed.into_iter().chain(remaining.into_iter().rev()).filter_map(|(player, target)| {
            self.destruction_reactions(player, target).map(|reactions| (player, target, reactions))
        }).collect();
        let count = destructions.len() as i64;
        for (player, target, reactions) in destructions {
            self.destroy_prepared(player, target, reactions);
        }
        if protection.count {
            self.top_effect().number = Some(count);
        }
    }

    /// A unit was K.O.'d in battle (rule 7-1-4-1-2): the unit it battled (the other party of the nearest battle, still on the field)
    /// sets off its `on-battle-ko` effects.
    fn fire_opposing_destroy_trigger(&mut self, destroyed: Handle) {
        if self.game.0.trigger_mask & Trigger::OnDestroyInBattle.bit() == 0 {
            return;
        }
        let other = self.stack.iter().rev().find_map(|x| match x {
            Task::Battle { source, target: TargetRef::Unit(t), .. } if *t == destroyed => Some(*source),
            Task::Battle { source, target: TargetRef::Unit(t), .. } if *source == destroyed => Some(*t),
            Task::Battle { .. } => Some(Handle(u32::MAX)),
            _ => None,
        });
        let Some((o, z, i)) = other.and_then(|h| self.locate(h)) else { return };
        if !self.ctx().is_unit_zone(z) {
            return;
        }
        crate::cov::hit("battle-ko-fired");
        let (h, d) = (self.players[o].zones[z][i].handle, self.players[o].zones[z][i].def);
        self.fire(Trigger::OnDestroyInBattle, o, h, d);
    }

    fn destroy(&mut self, player: usize, handle: Handle) {
        if let Some(reactions) = self.destruction_reactions(player, handle) {
            self.destroy_prepared(player, handle, reactions);
        }
    }

    fn destruction_reactions(&self, player: usize, handle: Handle) -> Option<(bool, Vec<EffectTask>)> {
        let (owner, zone, index) = self.locate(handle)?;
        let roles = self.game.0.ruleset.roles;
        if owner != player || (zone != roles.board && Some(zone) != roles.support_zone) {
            return None;
        }
        let card = &self.players[owner].zones[zone][index];
        let mut reactions = self.departure_reactions(player, handle, card.def, roles.trash, false);
        reactions.extend(self.event_tasks(Trigger::OnCardDestroyed, player, handle, card.def, false, 1, None));
        Some((self.ctx().negated(card), reactions))
    }

    fn destroy_prepared(&mut self, player: usize, handle: Handle, (negated, reactions): (bool, Vec<EffectTask>)) {
        let rs = &self.game.0.ruleset;
        let (board, trash) = (rs.roles.board, rs.roles.trash);
        // A card on the board, or (by effect) in the stage zone.
        let found = std::iter::once(board).chain(rs.roles.support_zone).find_map(|z| self.players[player].zones[z].iter().position(|c| c.handle == handle).map(|p| (z, p)));
        let Some((board, pos)) = found else { return };
        if let Some(Task::Effect(task)) = self.stack.last_mut()
            && task.stage == 2 && task.chosen == Some(handle) && task.sub == 1
            && matches!(self.game.0.cards[task.def].effects[task.effect].actions.get(task.action), Some(Block::RemoveThat { require_success: true }))
        {
            task.sub = 2;
        }
        if board != rs.roles.board {
            crate::cov::hit("remove-from-stage");
        }
        let mut inst = self.take_from(player, board, pos);
        inst.rested = false;
        inst.clear_temp();
        // Attached cards go back to the pool.
        let back = std::mem::take(&mut inst.attached);
        self.return_cards(player, back);
        let di = inst.def;
        self.put_in(player, trash, inst);
        self.mark_turn(player, MarkKind::Destroyed, di, None, player);
        if negated {
            crate::cov::hit("negated-on-ko");
        } else {
            self.fire(Trigger::OnDestroyed, player, handle, di);
        }
        self.queued.extend(reactions);
    }

    /// Deal `n` damage to `p`: cards leave the top of the damage zone for its declared zone
    /// (queueing their `on-taken` effects if the zone says so). With `banish` they go to the trash
    /// instead, with no trigger and no question. Damage with the zone empty eliminates the player.
    ///
    /// `dealer` is the player whose attack or effect deals it and `hit_by` the attacking unit of an attack's damage. A replacement
    /// effect of the damaged player ("if you would take damage, ... instead", rule 8-1-3-4) is asked first, for the whole damage
    /// (rule 8-1-3-4-4); when it applies nothing of the damage happens.
    pub(crate) fn deal_damage_by(&mut self, p: usize, n: u32, discard_damage_cards: bool, dealer: usize, hit_by: Option<Handle>) {
        if self.game.0.ruleset.damage_zone.is_none() {
            return;
        }
        if n > 0 && self.game.0.trigger_mask & Trigger::InsteadOfDamage.bit() != 0 {
            let lh = self.game.0.ruleset.roles.primary_unit.and_then(|z| self.players[p].zones[z].first()).map(|c| c.handle);
            if let Some(h) = lh {
                if self.ask_replacement(p, h, Leaving::Damage { n, discard_damage_cards, dealer, hit_by }, 0) {
                    return;
                }
            }
        }
        self.damage_now(p, n, discard_damage_cards, dealer, hit_by);
    }

    /// Damage that nothing dealt (no dealer, no attacking unit): the damaged player's own replacement effects still apply.
    #[cfg(test)]
    pub(crate) fn deal_damage(&mut self, p: usize, n: u32, discard_damage_cards: bool) {
        self.deal_damage_by(p, n, discard_damage_cards, p, None);
    }

    /// The damage is dealt now (no replacement effect applies): its events, the points, and the attacker's `on-hit`.
    fn damage_now(&mut self, p: usize, n: u32, discard_damage_cards: bool, dealer: usize, hit_by: Option<Handle>) {
        let Some(dz) = self.game.0.ruleset.damage_zone else { return };
        // `survive-on-last`: only damage dealt to a zone that is already empty loses; what is left of
        // a hit that empties the zone is lost.
        let was_empty = self.players[p].zones[dz].is_empty();
        if n > 0 && self.game.0.trigger_mask & (Trigger::OnDamaged.bit() | Trigger::OnDamageDealt.bit()) != 0 {
            // rule 4-6-2: the player takes damage (one event however many points); no card is the subject
            let primary_unit = |st: &State, q: usize| st.game.0.ruleset.roles.primary_unit.and_then(|z| st.players[q].zones[z].first()).map(|c| (c.handle, c.def));
            if let Some((h, d)) = primary_unit(self, p) {
                crate::cov::hit("on-damaged");
                self.fire_event(Trigger::OnDamaged, p, h, d, false);
            }
            // "when you deal damage to your opponent's Life": the dealer's effects (open question 72, provisional reading: attacks and
            // effects alike)
            if dealer != p {
                if let Some((h, d)) = primary_unit(self, dealer) {
                    crate::cov::hit("on-damage-dealt");
                    self.fire_event(Trigger::OnDamageDealt, dealer, h, d, false);
                }
            }
        }
        self.damage_points(p, n, discard_damage_cards, was_empty);
        if let Some(a) = hit_by {
            self.fire_hit(p, a);
        }
    }

    /// Deal `n` points of a damage that began with the zone empty or not (`was_empty`). With `damage_one_at_a_time`, a point
    /// whose card gets a question stops here, and the rest is dealt once that question (and the effect it starts) is done.
    fn damage_points(&mut self, p: usize, n: u32, discard_damage_cards: bool, was_empty: bool) {
        let game = self.game.0.clone();
        let Some(dz) = game.ruleset.damage_zone else { return };
        let Some(def) = game.ruleset.zones[dz].damage else { return };
        for k in 0..n {
            if !self.alive[p] || self.result.is_some() {
                break;
            }
            if self.players[p].zones[dz].is_empty() {
                if game.ruleset.last_damage == LastDamage::SurviveOnLast && !was_empty {
                    break;
                }
                self.eliminate(vec![(p, EndReason::DamageOut)]);
                break;
            }
            let c = self.take_from(p, dz, 0);
            let (h, di) = (c.handle, c.def);
            if discard_damage_cards {
                self.put_in(p, game.ruleset.roles.trash, c);
                continue;
            }
            if self.ctx().redirects_buffer_hand_move(p, dz, def.to, &c) {
                self.put_buffer_at_library_bottom(p, c);
                continue;
            }
            if c.face_up && self.ctx().face_up_buffer_rule(p) == FaceUpBufferRule::DamageToLibrary {
                self.put_buffer_at_library_bottom(p, c);
                if def.check_in.is_some() {
                    continue;
                }
            } else {
                let known = c.face_up && def.face_up_open;
                let destination = def.check_in.unwrap_or(def.to);
                self.put_in(p, destination, c);
                if known && def.check_in.is_some() {
                    self.players[p].zones[destination].last_mut().expect("the checked card just entered").face_up = true;
                }
            }
            if def.triggers {
                self.queued_taken.push((p, h, di));
                if game.ruleset.damage_batching == DamageBatching::PerPoint && k + 1 < n {
                    // Rules 4-6-2-2, 7-1-4-1-1-3, 8-6-2-1: the damage is suspended while this card's [Trigger] is handled.
                    crate::cov::hit("damage-one-at-a-time");
                    self.queued_damage = Some((p, n - k - 1, discard_damage_cards, was_empty));
                    break;
                }
            }
        }
    }

    fn damage_rule(&self) -> Option<DamageZone> {
        let rules = &self.game.0.ruleset;
        rules.damage_zone.and_then(|zone| rules.zones[zone].damage)
    }

    fn finish_damage_check(&mut self, player: usize, source: Handle) {
        if let Some(rule) = self.damage_rule() {
            if let Some((owner, zone, index)) = self.locate(source).filter(|&(owner, zone, _)| owner == player && rule.check_in == Some(zone)) {
                let card = self.take_from(owner, zone, index);
                self.put_in(owner, rule.to, card);
            }
        }
    }

    // ------------------------------------------------------------ turn machinery

    fn next_phase(&mut self) {
        if self.phase + 1 >= self.game.0.ruleset.phases.len() {
            // The last phase is over: the end-of-turn effects resolve, and then the next turn begins
            // (`advance` sees `ending` and an empty queue).
            self.fire_turn(Trigger::EndOfTurn, Trigger::EndOfOpponentTurn);
            self.ending = true;
        } else {
            self.phase += 1;
            self.phase_started = false;
        }
    }

    /// Start the next effect kept for the end of this turn, or ask its player which one comes next. False when none is left.
    fn start_delayed(&mut self) -> bool {
        let Some((p, due)) = ending_processes(&self.ctx()) else { return false };
        if due.len() >= 2 && self.alive[p] {
            crate::cov::hit("delayed-order-asked");
            self.offer(ending_prompt(p, &due));
        } else {
            self.run_end_process(p, due[0]);
        }
        true
    }

    fn run_end_process(&mut self, player: usize, process: EndProcess) {
        match process {
            EndProcess::Delayed(index) => self.run_delayed(player, index),
            EndProcess::Expiry(origin, boundary) => self.end_expiries(boundary, |_, candidate| candidate == Some(origin)),
            EndProcess::LegacyExpiry => self.end_expiries(EndBoundary::Explicit, |owner, origin| owner == player && origin.is_none()),
        }
    }

    fn expiry_origin(&mut self, until: u32, duration: BonusDuration) -> Option<ExpiryOrigin> {
        if !self.game.0.ruleset.order_phase_expiries
            || !(split_deadline(until).1 || matches!(duration, BonusDuration::EndOfTurn | BonusDuration::EndOfYourNextTurn | BonusDuration::EndOfOpponentNextTurn))
        {
            return None;
        }
        let Some(Task::Effect(effect)) = self.stack.iter().rev().find(|task| matches!(task, Task::Effect(_))) else { return None };
        let group = effect.expiry_group.unwrap_or_else(|| {
            expiry_entries(&self.players).filter_map(|(_, _, origin)| origin.map(|origin| origin.group))
                .chain(self.stack.iter().filter_map(|task| match task { Task::Effect(effect) => effect.expiry_group, _ => None }))
                .max().unwrap_or(0) + 1
        });
        let origin = ExpiryOrigin { group, controller: effect.player, def: effect.def, effect: effect.effect };
        if let Some(Task::Effect(effect)) = self.stack.iter_mut().rev().find(|task| matches!(task, Task::Effect(_))) {
            effect.expiry_group = Some(group);
        }
        Some(origin)
    }

    #[cfg(test)]
    pub(crate) fn expire_end_phase(&mut self) {
        self.end_expiries(EndBoundary::Explicit, |_, _| true);
    }

    fn end_expiries(&mut self, boundary: EndBoundary, expire: impl Fn(usize, Option<ExpiryOrigin>) -> bool) {
        let turn = self.turn;
        let keep = |owner, until, origin| expiry_due(until, turn, origin) != Some(boundary) || !expire(owner, origin);
        for (owner, player) in self.players.iter_mut().enumerate() {
            player.rules.retain(|rule| keep(rule.controller, rule.until, rule.origin));
            for card in player.zones.iter_mut().flatten() {
                card.lasting_mods.retain(|(_, _, until, origin)| keep(owner, *until, *origin));
                card.lasting_grants.retain(|(_, until, origin)| keep(owner, *until, *origin));
                card.base_sets.retain(|set| keep(owner, set.until, set.origin));
            }
        }
    }

    /// Rule 6-5-1: the effects kept for the start of this Main Phase activate, the turn player's first and then the others', each
    /// player's in the order they were made (effects kept this way by different cards could be ordered by their player; open question
    /// 88). A kept effect of an earlier turn that never met its Main Phase is forgotten.
    fn start_main_kept(&mut self) {
        let game = self.game.0.clone();
        let turn = self.turn;
        for ps in self.players.iter_mut() {
            ps.delayed.retain(|d| !(matches!(d.at(&game), DelayedAt::MainStart(_)) && d.turn < turn));
        }
        let mut order: Vec<(usize, usize)> = Vec::new();
        for p in self.ctx().each_player(self.active) {
            if !self.alive[p] {
                continue;
            }
            for (i, d) in self.players[p].delayed.iter().enumerate() {
                if matches!(d.at(&game), DelayedAt::MainStart(_)) && d.turn == turn {
                    order.push((p, i));
                }
            }
        }
        // the last to run is put on the stack first (descending positions per player, so removing one leaves the others' places)
        for &(p, i) in order.iter().rev() {
            crate::cov::hit("delayed-main-start");
            self.run_delayed(p, i);
        }
    }

    /// Take the kept effect `k` of player `p` off its list and put it on the queue, from its first kept block.
    fn run_delayed(&mut self, p: usize, k: usize) {
        let d = self.players[p].delayed.remove(k);
        crate::cov::hit("delayed-ran");
        self.stack.push(Task::Effect(EffectTask { player: p, source: d.source, def: d.def, effect: d.effect, stage: 2, action: d.action + 1, sub: 0, chosen: d.chosen, number: None, expiry_group: None }));
    }

    /// An extra turn of the active player is about to be queued: every effect already waiting for a LATER turn that belongs to another
    /// seat than the one that made it ("until the end of your opponent's next End Phase", "at the start of your opponent's next Main
    /// Phase", ...) moves one turn later, because the extra turn is not the opponent's turn and must not use it up. Effects measured
    /// from the active player's own turns, and effects that end with the current turn, are left alone (provisional reading, Q84).
    /// Effects made after the extra turn is queued get the right turn from `Ctx::next_turn_of`.
    fn postpone_opponent_deadlines_for_extra_turn(&mut self) {
        let game = self.game.0.clone();
        let this_turn = self.turn;
        // for the active seat's own deadlines nothing changes, so they are decided on the numbering as it is before the extra turn
        let ctx = self.ctx();
        let later = |until: u32, origin: Option<ExpiryOrigin>| -> u32 {
            if until == UNTIL_LEFT {
                return until;
            }
            let Some(origin) = origin else { return until };
            let (deadline, end_phase) = split_deadline(until);
            // the turn whose end the effect waits for: an End Phase deadline names it, any other deadline is the start of the turn after it
            let ends = if end_phase { deadline } else { deadline.saturating_sub(1) };
            if ends <= this_turn {
                return until;
            }
            match ctx.seat_of_future_turn(ends) {
                Some(seat) if seat != origin.controller => join_deadline(deadline.saturating_add(1), end_phase),
                _ => until,
            }
        };
        let mut new_rules: Vec<Vec<u32>> = Vec::new();
        for player in self.players.iter() {
            new_rules.push(player.rules.iter().map(|rule| later(rule.until, rule.origin)).collect());
        }
        let mut new_cards: Vec<Vec<(Vec<u32>, Vec<u32>, Vec<u32>)>> = Vec::new();
        for player in self.players.iter() {
            new_cards.push(player.zones.iter().flatten().map(|card| (
                card.lasting_mods.iter().map(|&(_, _, until, origin)| later(until, origin)).collect(),
                card.lasting_grants.iter().map(|&(_, until, origin)| later(until, origin)).collect(),
                card.base_sets.iter().map(|set| later(set.until, set.origin)).collect(),
            )).collect());
        }
        let mut new_delayed: Vec<Vec<u32>> = Vec::new();
        for (seat, player) in self.players.iter().enumerate() {
            new_delayed.push(player.delayed.iter().map(|d| {
                if matches!(d.at(&game), DelayedAt::MainStart(_)) && d.turn > this_turn && ctx.seat_of_future_turn(d.turn).is_some_and(|s| s != seat) {
                    d.turn.saturating_add(1)
                } else {
                    d.turn
                }
            }).collect());
        }
        drop(ctx);
        for (player, rules) in self.players.iter_mut().zip(new_rules) {
            for (rule, until) in player.rules.iter_mut().zip(rules) {
                rule.until = until;
            }
        }
        for (player, cards) in self.players.iter_mut().zip(new_cards) {
            for (card, (mods, grants, sets)) in player.zones.iter_mut().flatten().zip(cards) {
                for (m, until) in card.lasting_mods.iter_mut().zip(mods) {
                    m.2 = until;
                }
                for (g, until) in card.lasting_grants.iter_mut().zip(grants) {
                    g.1 = until;
                }
                for (set, until) in card.base_sets.iter_mut().zip(sets) {
                    set.until = until;
                }
            }
        }
        for (player, turns) in self.players.iter_mut().zip(new_delayed) {
            for (d, turn) in player.delayed.iter_mut().zip(turns) {
                d.turn = turn;
            }
        }
    }

    /// Hand the turn to the next player still in the game.
    fn begin_next_turn(&mut self) {
        // the record of what happened in the turn ends with it
        self.players.iter_mut().for_each(|ps| ps.turn_log.clear());
        self.memories.clear();
        self.ending = false;
        self.phase = 0;
        self.phase_started = false;
        self.place_given_at_turn_start = None;
        self.turn = self.turn.saturating_add(1);
        self.actions_this_turn = 0;
        // an extra turn: the same player goes again (a player who has left the game takes none)
        if self.players[self.active].extra_turns > 0 && self.alive[self.active] {
            crate::cov::hit("extra-turn-taken");
            self.players[self.active].extra_turns -= 1;
        } else {
            self.players.iter_mut().for_each(|ps| ps.extra_turns = 0);
            self.active = self.next_alive(self.active);
        }
    }

    /// Run everything that happens by itself until the next decision or the end.
    fn advance(&mut self) {
        let game = self.game.0.clone();
        loop {
            self.run_tasks();
            if self.result.is_some() || self.prompt.is_some() {
                return;
            }
            if self.ending {
                // Rule 6-6-1-2: once the end-of-turn effects are over, the effects kept for the end of this turn run, the turn
                // player's first, each player's in the order they choose.
                if self.start_delayed() {
                    continue;
                }
                if !game.ruleset.order_phase_expiries {
                    self.end_expiries(EndBoundary::Explicit, |_, _| true);
                }
                // a leader's rule: the player whose library ran out this turn loses now, at its end (rule 1-3-1)
                let out: Vec<(usize, EndReason)> = (0..self.n_players()).filter(|&p| self.alive[p] && self.players[p].deck_out_pending).map(|p| (p, EndReason::DeckOut)).collect();
                if !out.is_empty() {
                    crate::cov::hit("deck-out-lost-at-end-of-turn");
                    self.players.iter_mut().for_each(|ps| ps.deck_out_pending = false);
                    self.eliminate(out);
                    if self.result.is_some() {
                        return;
                    }
                }
                self.begin_next_turn();
                continue;
            }
            if !self.alive[self.active] {
                // The active player is out of the game: the turn passes on.
                self.begin_next_turn();
                continue;
            }
            if !self.phase_started {
                if self.phase == 0 && self.turn > game.ruleset.turn_limit.turns {
                    let tb = game.ruleset.turn_limit.tiebreak;
                    let value = |st: &State, p: usize| match tb {
                        Tiebreak::Counter(c) => st.players[p].counters[c],
                        Tiebreak::ZoneSize(z) => st.players[p].zones[z].len() as i64,
                    };
                    // The highest value among the players still in wins; a tie at the top is a draw.
                    let best = (0..self.n_players()).filter(|&p| self.alive[p]).map(|p| value(self, p)).max().unwrap_or(0);
                    let tops: Vec<usize> = (0..self.n_players()).filter(|&p| self.alive[p] && value(self, p) == best).collect();
                    let winner = if tops.len() == 1 { Some(tops[0]) } else { None };
                    self.end_game(winner, EndReason::TurnLimit);
                    return;
                }
                self.phase_started = true;
                if self.phase == 0 {
                    // A new turn begins: count it for its seat and forget the abilities used in the last one.
                    self.turns_taken[self.active] = self.turns_taken[self.active].saturating_add(1);
                    self.used.clear();
                    self.place_given_at_turn_start = self.place_given_target_handle(self.active);
                }
                for step in &game.ruleset.phases[self.phase].auto {
                    let p = self.active;
                    self.run_step(step, p, true);
                    if self.result.is_some() || !self.alive[p] {
                        break;
                    }
                }
                if self.result.is_some() {
                    return;
                }
                if self.phase == 0 && self.alive[self.active] {
                    self.fire_turn(Trigger::StartOfTurn, Trigger::StartOfOpponentTurn);
                }
                if !game.ruleset.phases[self.phase].allow.is_empty() && self.alive[self.active] {
                    self.start_main_kept();
                }
                continue;
            }
            if game.ruleset.phases[self.phase].allow.is_empty() {
                self.next_phase();
                continue;
            }
            return;
        }
    }

    // ------------------------------------------------------------ response windows

    /// The battle (attack waiting to be carried out) the window on top of the queue belongs to:
    /// its index in the queue and what the responders may know about it. Windows after an action
    /// without a battle (a played card) have none.
    fn window_battle(&self) -> Option<(usize, TargetRef, u32, bool)> {
        let top = self.stack.len().checked_sub(1)?;
        let bi = self.stack[..top].iter().rposition(|x| matches!(x, Task::Battle { .. }))?;
        match &self.stack[bi] {
            Task::Battle { target, redirects, held_blocker, .. } => Some((bi, *target, *redirects, *held_blocker)),
            _ => None,
        }
    }

    fn step_window(&mut self) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let Some(Task::Window { window, responders, pos, passes, .. }) = self.stack.last().cloned() else { return };
        // The next response window does not open after an interrupted battle. A window configured to finish still accepts
        // responses if it was already underway when a combatant left.
        if let Some((bi, _, _, _)) = self.window_battle() {
            if let Task::Battle { player, source, target, step, .. } = self.stack[bi].clone() {
                let gone = step == BATTLE_INTERRUPTED || match target {
                    TargetRef::Player(_) => self.locate(source).is_none_or(|(o, z, _)| o != player || !self.ctx().fighter_zones().any(|f| f == z)),
                    TargetRef::Unit(_) => self.battle_sides(player, source, target).is_none(),
                };
                if gone && !(rs.windows[window].finish_if_battle_interrupted && pos > 0) {
                    crate::cov::hit("battle-ended-early");
                    self.stack.pop();
                    return;
                }
            }
        }
        // A block step is skipped (nobody is asked) when the attacker cannot be blocked.
        if rs.windows[window].skip_if_unblockable {
            let unblockable = self.window_battle().is_some_and(|(bi, _, _, _)| match self.stack[bi] {
                Task::Battle { source, .. } => self.locate(source).is_some_and(|(o, z, i)| {
                    self.ctx().has_flag(o, z, &self.players[o].zones[z][i], FlagMeaning::Unblockable)
                }),
                _ => false,
            });
            if unblockable {
                self.close_window(window);
                return;
            }
        }
        if passes >= responders.len() {
            self.close_window(window);
            return;
        }
        let r = responders[pos % responders.len()];
        let bump = |st: &mut State| {
            if let Some(Task::Window { pos, passes, .. }) = st.stack.last_mut() {
                *pos += 1;
                *passes += 1;
            }
        };
        if !self.alive[r] {
            bump(self);
            return;
        }
        // Pass is always the first option, so asking never depends on what is in hand: the
        // other players learn nothing from being asked.
        let battle = self.window_battle().map(|(_, t, n, h)| (t, n, h));
        let options = response_options(&self.ctx(), window, r, battle, false);
        if rs.windows[window].skip_if_only_pass && options == [Opt::Pass] {
            crate::cov::hit("window-skipped-only-pass");
            bump(self);
            return;
        }
        self.offer(Prompt { player: r, purpose: Purpose::Respond, options, auto: false });
    }

    /// Rebuild a response question during save restoration or replay.
    pub(crate) fn response_prompt_options(&self, legacy_counter_targets: bool) -> Option<Vec<Opt>> {
        let prompt = self.prompt.as_ref().filter(|p| p.purpose == Purpose::Respond)?;
        let Some(Task::Window { window, .. }) = self.stack.last() else { return None };
        let battle = self.window_battle().map(|(_, target, redirects, held)| (target, redirects, held));
        Some(response_options(&self.ctx(), *window, prompt.player, battle, legacy_counter_targets))
    }

    fn close_window(&mut self, window: usize) {
        let game = self.game.0.clone();
        let target = if game.trigger_mask & Trigger::OnAttackedAfterRedirect.bit() != 0 && game.ruleset.windows[window].redirect.is_some() {
            self.window_battle().and_then(|(_, target, redirects, _)| match target {
                TargetRef::Unit(handle) if redirects == 0 => Some(handle),
                _ => None,
            })
        } else {
            None
        };
        self.stack.pop();
        if let Some((owner, zone, index)) = target.and_then(|handle| self.locate(handle)) {
            let card = &self.players[owner].zones[zone][index];
            self.fire(Trigger::OnAttackedAfterRedirect, owner, card.handle, card.def);
        }
    }

    /// The answer to a response window question: pass, play the chosen response card, redirect
    /// the attack, or discard a counter.
    fn resolve_response(&mut self, player: usize, opt: Opt) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let Some(Task::Window { window, depth, .. }) = self.stack.last().cloned() else { return };
        let def = &rs.windows[window];
        let again = |st: &mut State, reset: bool| {
            if let Some(Task::Window { pos, passes, .. }) = st.stack.last_mut() {
                *pos += 1;
                *passes = if reset { 0 } else { *passes + 1 };
            }
        };
        match opt {
            Opt::Pass => again(self, false),
            Opt::Redirect(h) => {
                let (bi, _, _, _) = self.window_battle().expect("a redirect needs a battle");
                if let Task::Battle { target, redirects, .. } = &mut self.stack[bi] {
                    *target = TargetRef::Unit(h);
                    *redirects += 1;
                }
                // the blocker lies in the board zone or the leader zone (rule 10-1-4: any card with the keyword)
                let at = self.locate(h);
                if def.redirect.as_ref().is_some_and(|r| r.rest) {
                    if let Some((_, z, i)) = at {
                        self.set_rested(player, z, i);
                    }
                }
                if let Some((_, z, i)) = at {
                    let d = self.players[player].zones[z][i].def;
                    self.fire_event(Trigger::OnBlock, player, h, d, false);
                }
                if def.close_after_redirect {
                    crate::cov::hit("window-closed-by-redirect");
                    self.stack.pop(); // one block per battle: the window is over
                } else {
                    again(self, true); // after a redirect everybody may respond again
                }
            }
            Opt::Counter(h) | Opt::CounterTo { card: h, .. } => {
                let dc = def.counter.as_ref().expect("a counter needs a counter rule");
                let i = self.players[player].zones[dc.from].iter().position(|c| c.handle == h).expect("counter card is in the zone");
                // the value as it is in the zone (continuous effects may change a counter there, rule 2-8-2)
                let bonus = counter_value(&self.ctx(), player, dc, &self.players[player].zones[dc.from][i]);
                let mut inst = self.take_from(player, dc.from, i);
                inst.rested = false;
                inst.clear_temp();
                self.put_in(player, dc.to, inst);
                let (bi, defender, _, _) = self.window_battle().expect("a counter needs a battle");
                let recipient = match opt {
                    Opt::CounterTo { target, .. } => Some(target),
                    _ if dc.unit_recipients => counter_defender(&self.ctx(), defender),
                    _ => None,
                };
                if let Some((owner, zone, position)) = recipient.and_then(|unit| self.locate(unit)) {
                    if let Task::Battle { action, .. } = self.stack[bi]
                        && let ActionDef::Attack { stat, .. } = rs.actions[action] {
                        self.add_bonus(owner, zone, position, stat, bonus, BonusDuration::EndOfBattle, player);
                    }
                } else if let Task::Battle { bonus: previous, .. } = &mut self.stack[bi] {
                    *previous = previous.saturating_add(bonus);
                }
                again(self, true);
            }
            Opt::Card(h) => {
                let i = self.players[player].zones[def.from].iter().position(|c| c.handle == h).expect("response card is in the zone");
                let mut inst = self.take_from(player, def.from, i);
                let card = &game.cards[inst.def];
                let cost = self.ctx().stat(player, def.from, &inst, def.cost_stat);
                self.pay(player, def.pay, cost);
                let kind = &rs.kinds[card.kind];
                inst.rested = kind.enters_rested;
                let di = inst.def;
                self.put_in(player, kind.play_to, inst);
                again(self, true); // after a response everybody may respond again
                // Windows declared as nested in this one open now, above it (the first declared on top),
                // asking the opponents of the player who responded, or that player; never deeper than
                // their declared limit.
                for (wi, w) in rs.windows.iter().enumerate().rev() {
                    let Some(nest) = w.nested else { continue };
                    if nest.parent != window || depth + 1 > nest.limit {
                        continue;
                    }
                    let responders = match w.responders {
                        Responders::Actor => vec![player],
                        _ => self.opponents(player),
                    };
                    if !responders.is_empty() {
                        self.stack.push(Task::Window { window: wi, actor: player, responders, pos: 0, passes: 0, depth: depth + 1 });
                    }
                }
                // A one-shot response card (a [Counter] Event) was activated: what that sets off waits under its effect (8-6-3).
                if !self.ctx().is_unit_zone(kind.play_to) {
                    self.mark_turn(player, MarkKind::Activated, di, None, player);
                    self.fire_event(Trigger::OnCardActivated, player, h, di, false);
                    self.flush_queued();
                }
                // The response's effects resolve before the window continues.
                for (ei, e) in game.cards[di].effects.iter().enumerate().rev() {
                    if e.trigger == Trigger::OnResponse && e.window == Some(window) {
                        self.stack.push(Task::Effect(EffectTask { player, source: h, def: di, effect: ei, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
                    }
                }
            }
            _ => unreachable!("not a response option"),
        }
    }

    // ------------------------------------------------------------ setup

    fn set_setup(&mut self, step: usize, pos: usize) {
        if let Some(Task::Setup { step: s, pos: p }) = self.stack.first_mut() {
            *s = step;
            *p = pos;
        }
    }

    fn set_setup_deck_changed(&mut self, player: usize, zone: usize, changed: bool) {
        if zone == self.game.0.ruleset.roles.library && self.game.0.ruleset.shuffle_start_effect_decks
            && let Some(Task::Setup { pos, .. }) = self.stack.first_mut() && *pos & START_EFFECTS_ACTIVE != 0
        {
            if changed {
                *pos |= 1 << player;
            } else {
                *pos &= !(1 << player);
            }
        }
    }

    /// The seats in the order setup questions are asked: the active (first) player, then turn order.
    fn setup_order(&self) -> Vec<usize> {
        let n = self.n_players();
        (0..n).map(|i| (self.active + i) % n).collect()
    }

    /// Run the setup steps from the one in progress until a question is open or they are done.
    fn step_setup(&mut self) {
        let game = self.game.0.clone();
        let n = self.n_players();
        let Some(Task::Setup { step, pos }) = self.stack.first().cloned() else { return };
        if step >= game.ruleset.setup.len() {
            self.stack.remove(0);
            self.setup_deck_outs = None;
            self.first_seat = self.active;
            return;
        }
        match &game.ruleset.setup[step] {
            Step::FirstPlayer { mode: FirstMode::Flip } => {
                self.active = self.rng.below(n as u64) as usize;
                self.first_seat = self.active; // nobody chose: the first player counts as the one who did (see `start-effects`)
                self.set_setup(step + 1, 0);
            }
            Step::FirstPlayer { mode: FirstMode::FlipChoice } => {
                if pos == 0 {
                    // the seeded flip: which seat may choose
                    let chooser = self.rng.below(n as u64) as usize;
                    self.set_setup(step, chooser + 1);
                } else {
                    self.offer(Prompt { player: pos - 1, purpose: Purpose::FirstPlayer, options: (0..n).map(Opt::Seat).collect(), auto: false });
                }
            }
            Step::FirstPlayer { mode: FirstMode::Choice { seat } } => {
                self.offer(Prompt { player: *seat, purpose: Purpose::FirstPlayer, options: (0..n).map(Opt::Seat).collect(), auto: false });
            }
            Step::StartEffects => {
                if pos & START_EFFECTS_ACTIVE != 0 {
                    self.set_setup(step + 1, 0);
                    for player in 0..n {
                        if pos & (1 << player) != 0 {
                            self.shuffle_zone(player, game.ruleset.roles.library);
                        }
                    }
                    return;
                }
                let primary_unit = game.ruleset.roles.primary_unit;
                let mirror = n == 2 && primary_unit.is_some_and(|zone| {
                    self.players[0].zones[zone].first().zip(self.players[1].zones[zone].first())
                        .is_some_and(|(first, other)| first.def == other.def && game.cards[first.def].rules.mirror_uses_turn_order)
                });
                let chooser = if mirror { self.active } else { self.first_seat.min(n - 1) };
                if game.ruleset.shuffle_start_effect_decks {
                    self.set_setup(step, START_EFFECTS_ACTIVE);
                } else {
                    self.set_setup(step + 1, 0);
                }
                if game.trigger_mask & Trigger::OnGameStart.bit() != 0 {
                    let mut groups: Vec<Vec<EffectTask>> = Vec::new();
                    for k in 0..n {
                        let p = (chooser + k) % n;
                        let mut g = Vec::new();
                        if let Some(lz) = primary_unit {
                            for c in &self.players[p].zones[lz] {
                                for (i, e) in game.cards[c.def].effects.iter().enumerate() {
                                    if e.trigger == Trigger::OnGameStart && game.cards[c.def].needs.is_empty() {
                                        crate::cov::hit("start-of-game-effect");
                                        g.push(EffectTask { player: p, source: c.handle, def: c.def, effect: i, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None });
                                    }
                                }
                            }
                        }
                        if !g.is_empty() {
                            groups.push(g);
                        }
                    }
                    // the chooser's effects resolve first: they go on the stack last
                    for g in groups.into_iter().rev() {
                        self.flush_ordered(g);
                    }
                }
            }
            Step::Mulligan => {
                let order = self.setup_order();
                if pos >= n {
                    self.set_setup(step + 1, 0);
                } else {
                    // Always asked, even with nothing to gain, so being asked tells nothing.
                    self.offer(Prompt { player: order[pos], purpose: Purpose::Mulligan, options: vec![Opt::Yes, Opt::No], auto: false });
                }
            }
            other => {
                for p in 0..n {
                    self.run_step(other, p, false);
                }
                // Settle deck-outs once every seat has run the step: all of the seats that ran
                // out lose together (if that leaves nobody, it is a draw).
                let outs = self.setup_deck_outs.clone().unwrap_or_else(|| vec![false; n]);
                let out: Vec<(usize, EndReason)> = (0..n).filter(|&p| outs[p]).map(|p| (p, EndReason::DeckOut)).collect();
                if let Some(o) = &mut self.setup_deck_outs {
                    o.iter_mut().for_each(|x| *x = false);
                }
                self.eliminate(out);
                // A counter loss caused by the step (for example life set to 0) is settled the
                // same way, now, so later setup steps cannot undo it.
                self.check_end();
                if self.result.is_none() {
                    self.set_setup(step + 1, 0);
                }
            }
        }
    }

    /// Referee only. Invalidate references even if a shuffled card is drawn again
    /// during this same decision. Never include this list in an observation.
    pub fn apply_tracking_shuffles(&mut self, choice: Choice) -> Result<Vec<Handle>, GameError> {
        self.shuffled = Some(Vec::new());
        let result = self.apply(choice);
        let shuffled = self.shuffled.take().unwrap_or_default();
        result.map(|()| shuffled)
    }

    /// Return a player's hand to the library, shuffle, and draw the same number of cards.
    fn mulligan(&mut self, p: usize) {
        let roles = self.game.0.ruleset.roles;
        let k = self.players[p].zones[roles.hand].len();
        let mut cards = std::mem::take(&mut self.players[p].zones[roles.library]);
        cards.append(&mut self.players[p].zones[roles.hand]);
        if let Some(shuffled) = &mut self.shuffled {
            shuffled.extend(cards.iter().map(|card| card.handle));
        }
        if let Some(audit) = &mut self.audit { audit.shuffle = true; }
        self.rng.shuffle(&mut cards);
        cards.iter_mut().for_each(|c| c.face_up = false);
        self.players[p].zones[roles.library] = cards;
        self.players[p].known_bottom.clear();
        self.players[p].known_top.clear();
        for _ in 0..k {
            if !self.draw_one(p, roles.library, roles.hand) {
                break;
            }
        }
    }

    // ------------------------------------------------------------ trigger order

    /// Is a triggered effect that waits in the queue still there to resolve? Asked when it is about to be put in order (`step_order`)
    /// and again when it is about to start (`step_effect`, stage 0), so a card that was negated (rule 8-2) or lost its place in play
    /// after the effect was queued but before it resolved does nothing and is not offered to its owner.
    fn pending_trigger_present(&self, task: &EffectTask) -> bool {
        let card = &self.game.0.cards[task.def];
        let ctx = self.ctx();
        let trigger = card.effects[task.effect].trigger;
        let field_required = match trigger {
            Trigger::OnCardPlayed | Trigger::OnCardActivated | Trigger::OnOpponentAttack => true,
            Trigger::OnPlay => ctx.is_unit_zone(self.game.0.ruleset.kinds[card.kind].play_to),
            _ => false,
        };
        if field_required && !self.locate(task.source).is_some_and(|(owner, zone, _)| owner == task.player && ctx.is_unit_zone(zone)) {
            return false;
        }
        // rule 8-2: negation that arrives while the effect waits (another effect resolved first) makes it invalid, exactly as if it
        // had been negated when the event happened (`fire`, `event_tasks`). Effects already resolving (stage 1 and later) are not asked.
        if self.locate(task.source).is_some_and(|(o, z, i)| o == task.player && ctx.negated(&self.players[o].zones[z][i])) {
            crate::cov::hit("negated-while-waiting");
            return false;
        }
        if trigger != Trigger::Activate && ctx.trigger_negated_for(task.player, trigger, task.def) {
            crate::cov::hit("negated-trigger-rule-while-waiting");
            return false;
        }
        true
    }

    fn step_order(&mut self) {
        let Some(Task::Order { player, chosen, mut rest }) = self.stack.last().cloned() else { return };
        rest.retain(|task| self.pending_trigger_present(task));
        if rest.len() <= 1 || !self.alive[player] {
            let mut all = chosen;
            all.extend(rest);
            self.stack.pop();
            if self.alive[player] {
                // `all` is in resolution order: the first must end up on top.
                self.stack.extend(all.into_iter().rev().map(Task::Effect));
            }
            return;
        }
        let options = rest.iter().map(|t| Opt::Trigger { card: t.source, effect: t.effect }).collect();
        *self.stack.last_mut().unwrap() = Task::Order { player, chosen, rest };
        self.offer(Prompt { player, purpose: Purpose::Order, options, auto: false });
    }

    // ------------------------------------------------------------ effect queue

    /// Rebuild the open question from the queue (used when a state is rebuilt from an observation).
    pub(crate) fn reopen_question(&mut self) {
        if let Some(Task::Effect(e)) = self.stack.last_mut() {
            if e.stage == 1 {
                e.stage = 0; // the cost question is asked again
            }
        }
        self.run_tasks();
        // The order question of the effects kept for the end of the turn has no task on the queue.
        if self.prompt.is_none() && self.stack.is_empty() && self.ending && self.result.is_none() {
            if let Some((p, due)) = ending_processes(&self.ctx()) {
                if due.len() >= 2 {
                    self.prompt = Some(ending_prompt(p, &due));
                }
            }
        }
    }

    pub(crate) fn run_tasks(&mut self) {
        loop {
            if self.audit.is_some() { self.trace_visibility(); }
            self.check_end();
            if self.result.is_some() {
                self.resource_picks.clear();
            } else if self.prompt.is_none() && !self.resource_picks.is_empty() && self.settle_resource_picks() {
                // A play can queue its entry effects in the same step as the payment.
                // Park them on the saved task stack before pausing for the resource choice.
                // They must not resolve until the player has decided which cards paid.
                self.flush_triggers();
                return;
            }
            if self.result.is_some() || self.prompt.is_some() {
                self.queued.clear();
                self.queued_taken.clear();
                self.queued_damage = None;
                return;
            }
            self.spend_step();
            if self.result.is_some() {
                self.queued.clear();
                self.queued_taken.clear();
                self.queued_damage = None;
                return;
            }
            self.flush_triggers();
            // Look at the top task without cloning it (some carry lists): copy out what the next step needs.
            enum Next {
                Done,
                Effect(usize),
                Taken(usize),
                DamageTriggers,
                EntryTriggers,
                FinishTaken(usize, Handle),
                ClearReveals,
                Window,
                Enter,
                Setup,
                Order,
                Battle(usize, Handle, TargetRef, usize, i64, u8),
                Damage(usize, u32, bool, bool),
                Replace(usize),
                DestroyGroup,
                AttackCost(usize),
                AttackPayment(usize),
            }
            let next = match self.stack.last() {
                None => Next::Done,
                Some(Task::Effect(e)) => Next::Effect(e.player),
                Some(Task::Taken { player, .. }) => Next::Taken(*player),
                Some(Task::FinishTaken { player, source }) => Next::FinishTaken(*player, *source),
                Some(Task::ClearReveals(_)) => Next::ClearReveals,
                Some(Task::DamageTriggers(_)) => Next::DamageTriggers,
                Some(Task::EntryTriggers(_)) => Next::EntryTriggers,
                Some(Task::Window { .. }) => Next::Window,
                Some(Task::Enter { .. }) => Next::Enter,
                Some(Task::Setup { .. }) => Next::Setup,
                Some(Task::Order { .. }) => Next::Order,
                Some(Task::Battle { player, source, target, action, bonus, step, .. }) => Next::Battle(*player, *source, *target, *action, *bonus, *step),
                Some(Task::Damage { player, left, discard_damage_cards, was_empty }) => Next::Damage(*player, *left, *discard_damage_cards, *was_empty),
                Some(Task::Replace { player, .. }) => Next::Replace(*player),
                Some(Task::DestroyGroup { .. }) => Next::DestroyGroup,
                Some(Task::AttackCost { player, .. }) => Next::AttackCost(*player),
                Some(Task::AttackPayment { player, .. }) => Next::AttackPayment(*player),
            };
            match next {
                Next::Done => return,
                Next::Effect(player) if !self.alive[player] => {
                    // The player who controlled this effect is out of the game.
                    self.stack.pop();
                }
                Next::Effect(_) => self.step_effect(),
                Next::Taken(player) if !self.alive[player] => {
                    if let Some(Task::Taken { source, .. }) = self.stack.pop() {
                        self.finish_damage_check(player, source);
                    }
                }
                Next::Taken(player) => {
                    self.offer(Prompt { player, purpose: Purpose::Taken, options: vec![Opt::Yes, Opt::No], auto: false });
                }
                Next::FinishTaken(player, source) => {
                    self.stack.pop();
                    let game = &self.game.0;
                    if let Some((owner, zone, index)) = self.locate(source) {
                        if let Some(damage) = game.ruleset.damage_zone.and_then(|buffer| game.ruleset.zones[buffer].damage) {
                            if owner == player && damage.reveal_to == Some(zone) {
                                if let Some(destination) = damage.finish_to {
                                    let card = self.take_from(owner, zone, index);
                                    self.put_in(owner, destination, card);
                                }
                            }
                        }
                    }
                }
                Next::ClearReveals => {
                    let Some(Task::ClearReveals(cards)) = self.stack.pop() else { unreachable!() };
                    for handle in cards {
                        if !self.has_effect_reveal(handle) && !self.cost_reveals.contains(&handle)
                            && let Some((owner, zone, index)) = self.locate(handle)
                        {
                            self.players[owner].zones[zone][index].face_up = false;
                        }
                    }
                }
                Next::DamageTriggers => {
                    let Some(Task::DamageTriggers(batch)) = self.stack.pop() else { unreachable!() };
                    self.queued = batch;
                    self.flush_queued();
                }
                Next::EntryTriggers => {
                    let at = self.wait_index();
                    let mut batches = Vec::new();
                    while matches!(self.stack.last(), Some(Task::EntryTriggers(_))) {
                        let Some(Task::EntryTriggers(batch)) = self.stack.pop() else { unreachable!() };
                        batches.push(batch);
                    }
                    let waiting = self.stack.split_off(at.min(self.stack.len()));
                    for batch in batches.into_iter().rev() {
                        self.flush_ordered(self.prioritize_triggers(batch));
                    }
                    self.stack.extend(waiting);
                }
                Next::Damage(player, left, discard_damage_cards, was_empty) => {
                    self.stack.pop();
                    if self.alive[player] {
                        self.damage_points(player, left, discard_damage_cards, was_empty);
                    }
                }
                Next::Replace(player) => {
                    let Some(Task::Replace { target, leaving, tried, payment, applying, order, .. }) = self.stack.last() else { unreachable!("a replace task is on top") };
                    let (target, leaving, tried, payment, applying) = (*target, *leaving, *tried, *payment, *applying);
                    if applying {
                        self.stack.pop();
                        self.finish_group_protection(true);
                        if payment {
                            self.fail_cost();
                        }
                        continue;
                    }
                    let offer = if let Some(progress) = order {
                        if let Some(offer) = progress.selected {
                            Some(offer)
                        } else {
                            let candidates = self.single_replacement_order(player, target, leaving, progress);
                            match candidates.as_slice() {
                                [] => {
                                    self.stack.pop();
                                    self.leave_now(player, target, leaving);
                                    if payment {
                                        self.record_cost_bottom(target, leaving);
                                    }
                                    continue;
                                }
                                [offer] => {
                                    if let Some(Task::Replace { order: Some(progress), .. }) = self.stack.last_mut() {
                                        progress.selected = Some(*offer);
                                    }
                                    Some(*offer)
                                }
                                _ => {
                                    self.offer(Prompt { player, purpose: Purpose::ReplacementOrder, options: (0..candidates.len()).map(Opt::Mode).collect(), auto: false });
                                    continue;
                                }
                            }
                        }
                    } else {
                        self.replacement_offer(player, target, leaving, tried)
                    };
                    let effect = offer.and_then(|(def, effect, _)| effect.map(|effect| &self.game.0.cards[def].effects[effect]));
                    let required = effect.is_some_and(|effect| effect.required);
                    if required {
                        // no "you may" (open question 66): the replacement is applied without a question
                        crate::cov::hit("replacement-required");
                        self.offer(Prompt { player, purpose: Purpose::ReplaceMay, options: vec![Opt::Yes], auto: true });
                    } else if effect.is_none_or(|effect| effect.replace_short()) {
                        let options = replace_options(&self.ctx(), player);
                        self.offer(Prompt { player, purpose: Purpose::ReplaceInstead, options, auto: false });
                    } else {
                        self.offer(Prompt { player, purpose: Purpose::ReplaceMay, options: vec![Opt::Yes, Opt::No], auto: false });
                    }
                }
                Next::DestroyGroup => {
                    let Some(Task::DestroyGroup { remaining, confirmed, protection }) = self.stack.pop() else { unreachable!() };
                    self.resolve_destroy_group(remaining, confirmed, protection);
                }
                Next::AttackCost(player) if !self.alive[player] => {
                    self.stack.pop();
                }
                Next::AttackCost(player) => {
                    // asked even when one card is left to choose: answering by itself would show how many cards the hand holds
                    let hand = self.game.0.ruleset.roles.hand;
                    let options: Vec<Opt> = self.players[player].zones[hand].iter().map(|c| Opt::Card(c.handle)).collect();
                    if options.is_empty() {
                        self.stack.pop();
                    } else {
                        self.offer(Prompt { player, purpose: Purpose::CostDiscard, options, auto: false });
                    }
                }
                Next::AttackPayment(player) if !self.alive[player] => { self.stack.pop(); }
                Next::AttackPayment(_) => self.step_attack_payment(),
                Next::Window => self.step_window(),
                Next::Enter => self.step_enter(),
                Next::Setup => self.step_setup(),
                Next::Order => self.step_order(),
                Next::Battle(player, source, target, action, bonus, step) if self.game.0.ruleset.resolve_battle_in_steps => {
                    let set_step = |st: &mut State, k: u8| {
                        if let Some(Task::Battle { step, .. }) = st.stack.last_mut() {
                            *step = k;
                        }
                    };
                    match step {
                        0 => {
                            // The damage step (7-1-4). The battle stays on the queue: what it sets off ([Trigger] questions, [On K.O.]) is
                            // put on top and resolves while the battle lasts (8-6-2, 8-6-2-1), so a "during this battle" effect still has a
                            // battle to last for.
                            if matches!(target, TargetRef::Unit(_)) && self.battle_sides(player, source, target).is_none() {
                                set_step(self, 2);
                                continue;
                            }
                            set_step(self, 1);
                            self.resolve_battle(player, source, target, action, bonus);
                        }
                        BATTLE_INTERRUPTED => set_step(self, 2),
                        1 => {
                            // 7-1-5-1, 7-1-5-2: the battle ends and the end-of-battle effects activate (a card that has left play still
                            // counts as the one the other card battled).
                            set_step(self, 2);
                            crate::cov::hit("battle-end-steps");
                            if let Some(sides) = self.battle_parties(player, source, target) {
                                self.fire_battle_end(sides);
                            }
                        }
                        _ => {
                            // 7-1-5-2: the effects kept for the end of this battle activate (each player's in the order they choose)
                            if let Some((p, due)) = delayed_due_at(&self.ctx(), self.turn, DelayedAt::EndOfBattle) {
                                if due.len() >= 2 {
                                    crate::cov::hit("delayed-order-asked");
                                    self.offer(Prompt { player: p, purpose: Purpose::DelayedOrder, options: (0..due.len()).map(Opt::Mode).collect(), auto: false });
                                } else {
                                    self.run_delayed(p, due[0]);
                                }
                                continue;
                            }
                            // 7-1-5-3, 7-1-5-4: the battle-long effects become invalid; 7-1-5-5: back to the Main Phase.
                            self.stack.pop();
                            self.end_battle_bonuses();
                        }
                    }
                }
                Next::Battle(player, source, target, action, bonus, step) => {
                    self.stack.pop();
                    let before = if step == BATTLE_INTERRUPTED { None } else { self.battle_sides(player, source, target) };
                    if step != BATTLE_INTERRUPTED {
                        self.resolve_battle(player, source, target, action, bonus);
                    }
                    self.end_battle_bonuses();
                    if let Some(sides) = before {
                        self.fire_battle_end(sides);
                    }
                }
            }
        }
    }

    /// "That card" of the effect on top of the queue (none when the top is not an effect).
    fn top_effect_chosen(&self) -> Option<Handle> {
        match self.stack.last() {
            Some(Task::Effect(e)) => e.chosen,
            _ => None,
        }
    }

    fn top_effect(&mut self) -> &mut EffectTask {
        match self.stack.last_mut() {
            Some(Task::Effect(t)) => t,
            _ => panic!("top of the effect queue is not an effect"),
        }
    }

    fn cond_holds(&self, player: usize, source: Handle, c: &Cond) -> bool {
        match c {
            Cond::AttackTarget(f) => self.attack_target_is(player, f),
            _ => self.ctx().cond_holds(player, Some(source), c),
        }
    }

    /// Is the nearest pending attack aimed at a unit matching `f` (sides seen from `player`), as it is now?
    fn attack_target_is(&self, player: usize, f: &Filter) -> bool {
        attack_target_matches(&self.ctx(), &self.stack, player, f)
    }

    fn event_cause_card(&self) -> Option<(usize, usize, Trigger)> {
        match self.stack.iter().rev().find(|t| !matches!(t, Task::Replace { .. } | Task::DestroyGroup { .. })) {
            Some(Task::Effect(e)) if e.stage >= 1 => Some((e.player, e.def, self.game.0.cards[e.def].effects[e.effect].trigger)),
            _ => None,
        }
    }

    fn invoked_timing_negated(&self, player: usize, def: usize, effect: &Effect) -> bool {
        effect.invoked_timing.is_some_and(|timing| self.ctx().trigger_negated_for(player, timing, def))
    }

    /// The value of an amount for the effect task `t` (its remembered number included).
    fn effect_amount(&self, t: &EffectTask, a: &Amount) -> i64 {
        self.ctx().with_number(t.number).with_chosen(t.chosen).amount(t.player, Some(t.source), a)
    }

    /// The players a `who` refers to, seen from `player`.
    fn who_players(&self, who: Who, player: usize) -> Vec<usize> {
        self.ctx().who_players(who, player)
    }

    fn offer(&mut self, prompt: Prompt) {
        if let Some(audit) = &mut self.audit { audit.priority.insert(prompt.player); }
        if prompt.auto && prompt.options.len() == 1 {
            self.spend_step();
            if self.result.is_some() {
                return;
            }
            self.resolve_prompt(prompt, 0);
        } else {
            self.prompt = Some(prompt);
        }
    }

    /// Do the conditions of a `check` or an `if` hold for the effect task `t` ("that card" and the chosen number included)?
    fn checks_hold(&self, t: &EffectTask, conditions: &[Cond]) -> bool {
        effect_conditions_hold(&self.ctx(), &self.stack, t, conditions)
    }

    fn step_attack_payment(&mut self) {
        let Some(Task::AttackPayment { player, action, attacker, target, flags, legacy_discard, cursor }) = self.stack.last() else { unreachable!() };
        let (player, action, attacker, target, cursor) = (*player, *action, *attacker, *target, *cursor);
        let cost = attack_payment_cost(&self.game.0, flags, *legacy_discard).expect("validated attack cost");
        match cost_step(&self.ctx(), player, attacker, &cost, cursor) {
            CostStep::Done => {
                self.stack.pop();
                self.end_cost_reveals();
                self.continue_attack(action, attacker, target);
            }
            step => self.apply_cost_step(player, cursor, step),
        }
    }

    fn update_cost_cursor(&mut self, task_index: usize, cursor: CostCursor) {
        match self.stack.get_mut(task_index) {
            Some(Task::Effect(effect)) => {
                effect.action = cursor.part;
                effect.sub = cursor.sub;
                effect.chosen = cursor.chosen;
            }
            Some(Task::AttackPayment { cursor: current, .. }) => *current = cursor,
            _ => unreachable!("cost cursor belongs to the waiting payment"),
        }
    }

    fn apply_cost_step(&mut self, player: usize, mut cursor: CostCursor, step: CostStep) {
        let task_index = self.stack.len() - 1;
        match step {
            CostStep::Ask(prompt) => self.offer(prompt),
            CostStep::TakeBuffer { to, bottom } => {
                self.take_buffer_with_reveal(player, bottom, to, true);
                cursor.sub += 1;
                self.update_cost_cursor(task_index, cursor);
            }
            CostStep::TurnBuffer { up, bottom } => {
                self.turn_buffer_end(player, up, bottom);
                cursor.sub += 1;
                self.update_cost_cursor(task_index, cursor);
            }
            CostStep::PlaceLast(card) => {
                self.place_at_bottom(player, card);
                cursor.next();
                self.update_cost_cursor(task_index, cursor);
            }
            CostStep::ReturnFinished(count) => {
                self.returned_for_cost(player, count);
                cursor.next();
                self.update_cost_cursor(task_index, cursor);
            }
            CostStep::Next => {
                cursor.next();
                self.update_cost_cursor(task_index, cursor);
            }
            CostStep::Failed => self.fail_cost(),
            CostStep::Done => unreachable!(),
        }
    }

    fn answer_payment(&mut self, purpose: Purpose, option: Opt) -> bool {
        if !matches!(purpose, Purpose::CostAlternative | Purpose::CostDiscard | Purpose::CostPick | Purpose::TopOrBottom | Purpose::BottomOrder | Purpose::MoveGiven | Purpose::ReturnResource) {
            return false;
        }
        let game = self.game.0.clone();
        let attack_cost;
        let (player, source, mut cursor, remember, cost) = match self.stack.last() {
            Some(Task::Effect(task)) if task.stage == 3 => {
                let effect = &game.cards[task.def].effects[task.effect];
                (task.player, task.source, CostCursor { part: task.action, sub: task.sub, chosen: task.chosen }, effect.remember_cost, effect.cost.as_ref())
            }
            Some(Task::AttackPayment { player, attacker, flags, legacy_discard, cursor, .. }) => {
                attack_cost = attack_payment_cost(&game, flags, *legacy_discard);
                (*player, *attacker, *cursor, false, attack_cost.as_ref())
            }
            _ => return false,
        };
        let task_index = self.stack.len() - 1;
        let cost = cost.expect("cost stage has a cost");
        let whole = cost.question_parts()[cursor.part];
        let (part, progress) = whole.active(cursor.sub);
        match (purpose, option, part) {
            (Purpose::CostAlternative, Opt::Mode(index), Cost::Either(alternatives)) => {
                crate::cov::hit("cost-alternative");
                let alt = &alternatives[index];
                if alt.asks() {
                    cursor.sub = ((index as u32) + 1) << ALT_SHIFT;
                } else {
                    self.pay_cost(player, alt, source);
                    cursor.next();
                }
            }
            (Purpose::CostDiscard, Opt::Card(handle), Cost::Discard { .. }) => {
                crate::cov::hit("cost-discard");
                let roles = game.ruleset.roles;
                if let Some(index) = self.players[player].zones[roles.hand].iter().position(|card| card.handle == handle) {
                    let card = self.take_from(player, roles.hand, index);
                    let def = card.def;
                    self.put_in(player, roles.trash, card);
                    self.hand_trashed(player, handle, def);
                }
                cursor.sub += 1;
                if remember {
                    crate::cov::hit("remember-cost");
                    cursor.chosen = Some(handle);
                }
            }
            (Purpose::CostPick, Opt::Card(handle), Cost::Choose { block, count, order }) => {
                crate::cov::hit("cost-pick");
                if give_from_pool_choice(block, true) {
                    if progress == 0 {
                        cursor.chosen = Some(handle);
                    } else if let Some(unit) = cursor.chosen {
                        self.give_pool_card(unit, handle);
                        if !remember { cursor.chosen = None; }
                    }
                } else {
                    if remember {
                        crate::cov::hit("remember-cost");
                        cursor.chosen = Some(handle);
                        self.update_cost_cursor(task_index, cursor);
                    }
                    self.apply_selected(block, handle, player, source);
                    if matches!(**block, Block::Reveal { .. }) && game.ruleset.reveal_ends_with_cost {
                        if let Some((owner, zone, index)) = self.locate(handle) {
                            let revealed = &self.players[owner].zones[zone][index];
                            if revealed.face_up {
                                self.cost_reveals.push(handle);
                                self.mark_turn(owner, MarkKind::Revealed, revealed.def, None, player);
                            }
                        }
                    }
                    if self.stack.len() > task_index + 1 {
                        self.flag_replacement_payment(true);
                    } else if let Block::Move { to, top, face_up, private, reveal, .. } = **block {
                        self.record_cost_bottom(handle, Leaving::Move { to, top, face_up, private, reveal });
                        if private && let Some((owner, _, index)) = self.locate(handle).filter(|&(_, zone, _)| zone == to)
                        {
                            let library = &self.players[owner].zones[to];
                            if !*order {
                                self.disclose_private_batch(player, vec![(owner, library[index].def)]);
                            } else if progress + 1 == *count {
                                let identities = library.iter().rev().take(*count as usize)
                                    .map(|card| (owner, card.def)).collect();
                                self.disclose_private_batch(player, identities);
                            }
                        }
                    }
                }
                cursor.sub += 1;
            }
            (Purpose::TopOrBottom, choice, Cost::BufferCards { to, .. }) => {
                crate::cov::hit(if choice == Opt::Yes { "cost-life-top" } else { "cost-life-bottom" });
                self.take_buffer_with_reveal(player, choice == Opt::No, *to, true);
                cursor.sub += 1;
            }
            (Purpose::TopOrBottom, choice, Cost::TurnBuffer { up, .. }) => {
                self.turn_buffer_end(player, *up, choice == Opt::No);
                cursor.sub += 1;
            }
            (Purpose::BottomOrder, Opt::Card(handle), Cost::Choose { .. }) => {
                crate::cov::hit("cost-order");
                self.place_at_bottom(player, handle);
                cursor.sub += 1;
            }
            (Purpose::MoveGiven, Opt::Card(handle), Cost::DetachChosen { .. }) => {
                if let Some(card) = self.take_attached(player, handle) {
                    self.return_cards(player, vec![card]);
                    if let Some(ActionDef::Attach { pool, .. }) = game.ruleset.attach.map(|index| &game.ruleset.actions[index]) {
                        if let Some(card) = self.players[player].zones[*pool].iter_mut().find(|card| card.handle == handle) {
                            card.rested = true;
                        }
                    }
                }
                cursor.sub += 1;
            }
            (Purpose::ReturnResource, Opt::Card(handle), Cost::ReturnChosen { .. }) => {
                crate::cov::hit("return-chosen");
                self.return_one_resource(player, handle);
                cursor.sub += 1;
            }
            (Purpose::ReturnResource, Opt::No, Cost::ReturnChosen { .. }) => {
                crate::cov::hit("cost-return-chosen-stopped");
                self.returned_for_cost(player, progress);
                cursor.next();
            }
            _ => return false,
        }
        self.update_cost_cursor(task_index, cursor);
        true
    }

    fn step_effect(&mut self) {
        let game = self.game.0.clone();
        let t = *self.top_effect();
        let eff = &game.cards[t.def].effects[t.effect];
        match t.stage {
            APPLY_SELECTION => self.apply_selection_step(t, &eff.actions[t.action]),
            0 => {
                if !self.pending_trigger_present(&t) || self.invoked_timing_negated(t.player, t.def, eff) || eff.conditions.iter().any(|c| !self.cond_holds(t.player, t.source, c)) {
                    self.stack.pop();
                    return;
                }
                // A triggered effect with a once-per-turn limit does nothing if it was already used.
                if eff.trigger != Trigger::Activate && eff.once.is_some() && self.is_used(t.source, t.def, t.effect) {
                    crate::cov::hit("once-limit-stopped-a-trigger");
                    self.stack.pop();
                    return;
                }
                crate::cov::hit(eff.trigger.name());
                crate::coverage::record(&game.cards[t.def].id, "effect", t.effect, eff.trigger.name());
                if eff.trigger != Trigger::Activate && eff.once.is_some() {
                    crate::cov::hit("once-limited-trigger-ran");
                }
                // An `on-taken` effect was already agreed to by the owner's answer to the `Taken`
                // question (it has no cost; the loader refuses one), so it is never asked again.
                let ask = match &eff.cost {
                    None => eff.optional && eff.trigger != Trigger::OnTaken,
                    // Asked whether or not the cost can be paid (answering yes with an unpayable cost does nothing), so
                    // the opponent cannot tell from a missing question what the owner holds.
                    Some(_) => true,
                };
                if ask {
                    self.top_effect().stage = 1;
                    self.offer(Prompt { player: t.player, purpose: Purpose::PayCost, options: vec![Opt::Yes, Opt::No], auto: false });
                } else {
                    self.top_effect().stage = 2;
                    if eff.trigger != Trigger::Activate {
                        self.mark_used(t.source, t.def, t.effect);
                    }
                }
            }
            1 => unreachable!("a cost question is open, so the queue must not run"),
            3 => {
                let cost = eff.cost.as_ref().expect("cost stage has a cost");
                let cursor = CostCursor { part: t.action, sub: t.sub, chosen: t.chosen };
                match cost_step(&self.ctx(), t.player, t.source, cost, cursor) {
                    CostStep::Done => {
                        self.end_cost_reveals();
                        let top = self.top_effect();
                        top.stage = 2;
                        top.action = 0;
                        top.sub = 0;
                        if eff.trigger != Trigger::Activate && (!cost.has_move_self() || eff.trigger.is_replacement() && eff.once == Some(OnceScope::Name))
                            && !self.is_used(t.source, t.def, t.effect) {
                            self.mark_used(t.source, t.def, t.effect);
                        }
                    }
                    step => self.apply_cost_step(t.player, cursor, step),
                }
            }
            _ => {
                if t.action >= eff.actions.len() {
                    self.stack.pop();
                    let batches = self.stack.iter().rev().take_while(|task| matches!(task, Task::EntryTriggers(_))).count();
                    let first = self.stack.len() - batches;
                    self.stack[first..].reverse();
                    // picks kept for a `play` that was never reached are forgotten with the effect
                    if !self.picked.is_empty() && eff.actions.iter().any(|b| matches!(b, Block::Select { keep: true, .. })) {
                        self.picked.clear();
                    }
                    self.end_reveals();
                    return;
                }
                let continues_group = |block: &Block| matches!(block, Block::Play { group_entries: true, together: false, .. });
                if t.sub == 0 && continues_group(&eff.actions[t.action]) {
                    let join_previous = t.action > 0 && continues_group(&eff.actions[t.action - 1])
                        && !matches!(eff.actions[t.action], Block::Play { entry_group_start: true, .. });
                    self.ensure_entry_batch(join_previous);
                }
                self.exec_block(t, &eff.actions[t.action]);
            }
        }
    }

    /// A counting pick is over (`Pick::count`): the effect remembers how many of the picked cards the block acted on. A card that
    /// was to leave its zone (moved, K.O.'d) counts only if it did (a replacement effect may have kept it, rule 8-1-3-4).
    fn count_picks(&mut self, sel: &Selector) {
        if !sel.pick.is_some_and(|k| k.count) {
            return;
        }
        let t = *self.top_effect();
        let block = &self.game.0.cards[t.def].effects[t.effect].actions[t.action];
        if self.batch_removal(block, t.sub).is_some() {
            return;
        }
        let leaves = matches!(block, Block::Remove { .. } | Block::Move { .. });
        let n = self.picked.iter().filter(|&&h| !leaves || self.locate(h).is_none_or(|(_, z, _)| !sel.filter.has_zone(z))).count();
        crate::cov::hit("pick-counted");
        self.top_effect().number = Some(n as i64);
    }

    /// A selection is over: an ordered move goes on to the owners' ordering (`sub` holds the counts), any other block is done.
    fn end_selection(&mut self, block: &Block, sub: u32) {
        if let Some(pick) = self.batch_removal(block, sub) {
            let effect = *self.top_effect();
            let picked = std::mem::take(&mut self.picked);
            let targets = picked.into_iter().rev().filter_map(|target| {
                let (owner, _, _) = self.locate(target)?;
                (!self.departure_blocked(effect.player, target, effect.source, true)).then_some((owner, target))
            }).collect();
            self.finish_action();
            self.resolve_destroy_group(targets, Vec::new(), GroupProtection { count: pick.count, ..GroupProtection::default() });
            return;
        }
        let deferred = block.active_selector(sub).is_some_and(|sel| deferred_pick(&self.game.0.ruleset, block, sel));
        if let Block::Play { together, cost, on_play, rested, .. } = block
            && (*together || deferred && *cost == PlayCost::Free)
        {
            let t = *self.top_effect();
            let cards = std::mem::take(&mut self.picked);
            self.finish_action();
            if !cards.is_empty() {
                self.ensure_entry_batch(false);
            }
            for card in cards.into_iter().rev() {
                // The selected group is now public, including when there are replacements to choose (rule 3-7-6-1).
                if let Some((owner, zone, i)) = self.locate(card)
                    && self.game.0.ruleset.zones[zone].visibility != Visibility::Public
                {
                    self.players[owner].zones[zone][i].face_up = true;
                }
                let player = if block.selector().is_some_and(|sel| sel.filter.side == Side::Opponent) {
                    let Some((owner, _, _)) = self.locate(card) else { continue };
                    owner
                } else {
                    t.player
                };
                self.stack.push(Task::Enter { player, card, action: None, fire_play: *on_play, rested: *rested, grouped: true });
            }
            return;
        }
        if let Block::Move { order: true, also: Some(_), .. } = block {
            if sub & ALSO_PHASE == 0 {
                // the first pick is over: the second one starts (its picks counted afresh)
                crate::cov::hit("move-second-pick");
                if deferred && block.selector().and_then(|selector| selector.pick).is_some_and(|pick| pick.count) {
                    self.top_effect().number = Some(self.picked.len() as i64);
                } else if !deferred {
                    self.picked.clear();
                }
                self.top_effect().sub = (sub & !0x3F) | ALSO_PHASE;
                return;
            }
        }
        if let Block::Move { order: true, private, .. } = block {
            let t = *self.top_effect();
            self.top_effect().sub = sub | COUNT_PHASE;
            if *private {
                let cards = std::mem::take(&mut self.picked);
                self.move_private_batch(t, block, cards);
            } else if deferred {
                self.queue_selection(t, block);
            } else {
                self.picked.clear();
            }
        } else if deferred && !matches!(block, Block::Select { .. }) {
            let t = *self.top_effect();
            if matches!(block, Block::SetBase { copy: Some(CopyFrom::EachOther), .. }) {
                if let Some(card) = t.chosen {
                    self.apply_selected(block, card, t.player, t.source);
                }
                self.picked.clear();
                self.finish_action();
                return;
            }
            self.finish_action();
            self.queue_selection(t, block);
        } else {
            if !matches!(block, Block::Select { keep: true, .. }) {
                self.picked.clear();
            }
            self.finish_action();
        }
    }

    fn queue_selection(&mut self, task: EffectTask, block: &Block) {
        let cards = std::mem::take(&mut self.picked);
        let count_limit = if matches!(block, Block::Move { .. })
            && block.selector().and_then(|selector| selector.pick).is_some_and(|pick| pick.count)
        {
            self.top_effect().number = Some(0);
            if matches!(block, Block::Move { also: Some(_), .. }) { task.number.unwrap_or(0) as usize } else { cards.len() }
        } else {
            0
        };
        for (index, chosen) in cards.into_iter().enumerate().rev() {
            let sub = if index < count_limit { COUNT_SELECTED_MOVE }
                else if matches!(block, Block::Give { up_to: true, .. }) { GIVE_AMOUNT }
                else { 0 };
            self.stack.push(Task::Effect(EffectTask { stage: APPLY_SELECTION, chosen: Some(chosen), sub, ..task }));
        }
    }

    fn apply_selection_step(&mut self, task: EffectTask, block: &Block) {
        if matches!(block, Block::Give { up_to: true, .. }) {
            if task.sub == 0 {
                self.stack.pop();
            } else {
                self.exec_block(task, block);
            }
            return;
        }
        let card = task.chosen.expect("a selected action has a target");
        if task.sub & 1 != 0 {
            self.stack.pop();
            if task.sub & COUNT_SELECTED_MOVE != 0
                && block.selector().is_some_and(|sel| self.locate(card).is_none_or(|(_, zone, _)| !sel.filter.has_zone(zone)))
                && let Some(Task::Effect(parent)) = self.stack.iter_mut().rev().find(|entry| matches!(entry, Task::Effect(effect) if effect.stage != APPLY_SELECTION))
            {
                parent.number = Some(parent.number.unwrap_or(0) + 1);
            }
            return;
        }
        self.top_effect().sub |= 1;
        self.apply_selected(block, card, task.player, task.source);
    }

    fn disclose_private_batch(&mut self, actor: usize, mut identities: Vec<(usize, usize)>) {
        if self.game.0.ruleset.reveal_ordered_hand_moves {
            identities.sort_unstable();
            for (owner, def) in identities {
                self.mark_turn(owner, MarkKind::Revealed, def, None, actor);
            }
        }
    }

    fn move_private_batch(&mut self, task: EffectTask, block: &Block, cards: Vec<Handle>) {
        let library = self.game.0.ruleset.roles.library;
        let mut identities = Vec::new();
        for card in cards {
            self.apply_selected(block, card, task.player, task.source);
            if let Some((owner, zone, index)) = self.locate(card).filter(|&(_, zone, _)| zone == library) {
                identities.push((owner, self.players[owner].zones[zone][index].def));
            }
        }
        self.disclose_private_batch(task.player, identities);
    }

    fn batch_removal(&self, block: &Block, sub: u32) -> Option<Pick> {
        match block {
            Block::Remove { .. } => block.active_selector(sub).and_then(|sel| sel.pick).filter(|pick| pick.max > 1),
            _ => None,
        }
    }

    /// The ordering of an ordered move (rules 3-1-7, 3-1-8): first the controller orders their moved cards (the last ones of their
    /// library), then the other player theirs, one question per card from the bottom up; the last card of each needs none.
    fn order_moved(&mut self, t: EffectTask, top: bool) {
        match order_turn(&self.ctx(), t.player, t.sub, top) {
            None => self.finish_action(),
            Some((p, options)) if options.len() == 1 => {
                if !top && let Opt::Card(h) = options[0] {
                    self.place_at_bottom(p, h);
                }
                self.top_effect().sub = order_placed(t.sub, p == t.player);
            }
            Some((p, options)) => {
                crate::cov::hit("move-order-asked");
                self.offer(Prompt { player: p, purpose: if top { Purpose::TopOrder } else { Purpose::BottomOrder }, options, auto: false });
            }
        }
    }

    /// Rule 11-2-2: when the effect that revealed cards (and every effect it set off) has finished, the cards in secret
    /// areas are face down again, except face-up cards in a zone that counts as open for them (face-up from_buffer, 3-10-2-1).
    fn end_reveals(&mut self) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        if !self.revealed_buffer.is_empty() && !self.stack.iter().any(|t| matches!(t, Task::Effect(_))) {
            // Life cards revealed by an effect are set as unrevealed (11-2-2), those still in a Life area
            for h in std::mem::take(&mut self.revealed_buffer) {
                if let Some((o, z, i)) = self.locate(h) {
                    if Some(z) == rs.damage_zone {
                        self.players[o].zones[z][i].face_up = false;
                    }
                }
            }
        }
        if !rs.reveal_ends_with_effect || self.stack.iter().any(|t| matches!(t, Task::Effect(_))) {
            return;
        }
        for ps in self.players.iter_mut() {
            for (zi, z) in ps.zones.iter_mut().enumerate() {
                if rs.zones[zi].visibility == Visibility::Public || rs.zones[zi].damage.is_some_and(|d| d.face_up_open) {
                    continue;
                }
                z.iter_mut().for_each(|c| c.face_up = false);
            }
        }
    }

    fn has_effect_reveal(&self, handle: Handle) -> bool {
        self.stack.iter().any(|task| matches!(task, Task::ClearReveals(cards) if cards.contains(&handle)))
    }

    fn forget_effect_reveal(&mut self, handle: Handle) {
        if self.game.0.ruleset.scoped_reveals {
            for task in &mut self.stack {
                if let Task::ClearReveals(cards) = task {
                    cards.retain(|&card| card != handle);
                }
            }
        }
    }

    /// Turn the top (or the bottom) card of `p`'s damage zone face up or down, as a cost part.
    fn turn_buffer_end(&mut self, p: usize, up: bool, bottom: bool) {
        crate::cov::hit(match (up, bottom) {
            (true, false) => "cost-turn-life-top-up",
            (true, true) => "cost-turn-life-bottom-up",
            (false, false) => "cost-turn-life-top-down",
            (false, true) => "cost-turn-life-bottom-down",
        });
        if let Some(dz) = self.game.0.ruleset.damage_zone {
            let len = self.players[p].zones[dz].len();
            if len > 0 {
                self.set_card_face(p, dz, if bottom { len - 1 } else { 0 }, up);
            }
        }
    }

    fn set_card_face(&mut self, owner: usize, zone: usize, index: usize, up: bool) {
        self.forget_effect_reveal(self.players[owner].zones[zone][index].handle);
        self.players[owner].zones[zone][index].face_up = up;
    }

    fn reveal_for_effect(&mut self, owner: usize, zone: usize, index: usize) -> bool {
        let card = &self.players[owner].zones[zone][index];
        let handle = card.handle;
        let scoped = self.game.0.ruleset.scoped_reveals && matches!(self.stack.last(), Some(Task::Effect(effect)) if effect.stage == 2);
        if self.game.0.ruleset.zones[zone].visibility == Visibility::Public
            || (card.face_up && !(scoped && self.has_effect_reveal(handle)))
        {
            return false;
        }
        self.players[owner].zones[zone][index].face_up = true;
        if let Some(audit) = &mut self.audit {
            for seen in &mut audit.seen { seen.insert(handle); }
        }
        if scoped {
            self.stack.insert(self.stack.len() - 1, Task::ClearReveals(vec![handle]));
        }
        true
    }

    fn end_cost_reveals(&mut self) {
        self.end_cost_reveals_from(0);
    }

    fn end_cost_reveals_from(&mut self, first: usize) {
        for handle in self.cost_reveals.split_off(first) {
            if let Some((owner, zone, index)) = self.locate(handle) {
                self.players[owner].zones[zone][index].face_up = false;
            }
        }
    }

    fn finish_action(&mut self) {
        let t = self.top_effect();
        t.action += 1;
        t.sub = 0;
    }

    /// The cards a selector's filter matches for the effect's controller `player`: `(owner, handle)`,
    /// in a fixed order (sides in turn order, then zones, then zone order).
    #[allow(dead_code)]
    pub(crate) fn candidates(&self, player: usize, f: &Filter) -> Vec<(usize, Handle)> {
        self.ctx().candidates(player, f, true)
    }

    /// Run a block that picks cards with a selector: ask the chooser, pick at random, or take all.
    fn select_and_apply(&mut self, t: EffectTask, sel: &Selector, block: &Block) {
        // a filter tested against "that card" keeps the earlier card until this step picks (rules 8-4-4: the text refers to it)
        let keeps = sel.filter.that_card.is_some();
        if t.sub == 0 {
            // a new selection: "that card" is what this step picks (nothing if it picks nothing)
            if !keeps {
                self.top_effect().chosen = None;
            }
            // the picks of an earlier `select` with `keep` stay for the `play` that uses them
            if !matches!(block, Block::Select { keep: true, .. }) {
                self.picked.clear();
            }
        }
        if let Block::Move { order: true, top, remember_count, .. } = block {
            if t.sub & ORDER_PHASE != 0 {
                self.order_moved(t, *top);
                return;
            }
            if t.sub & COUNT_PHASE != 0 {
                // every move (and any replacement question it raised, 8-1-3-4) is over: each library grew by the cards moved there
                let lib = self.game.0.ruleset.roles.library;
                let Some(&opp) = self.opponents(t.player).first() else { return self.finish_action() };
                let (l_me, l_opp) = order_lengths(t.sub);
                let mine = (self.players[t.player].zones[lib].len() as u32).saturating_sub(l_me);
                let theirs = (self.players[opp].zones[lib].len() as u32).saturating_sub(l_opp);
                if *remember_count {
                    self.top_effect().number = Some((mine + theirs) as i64);
                }
                self.top_effect().sub = ORDER_PHASE | mine.min(255) | theirs.min(255) << 8 | mine.min(63) << 16 | theirs.min(63) << 22;
                return;
            }
            if t.sub == 0 {
                // a new selection: remember how long each library is (picks are counted in the low bits)
                let lib = self.game.0.ruleset.roles.library;
                let opp = self.opponents(t.player).first().copied().unwrap_or(t.player);
                let enc = order_start(self.players[t.player].zones[lib].len(), self.players[opp].zones[lib].len());
                self.top_effect().chosen = None;
                self.picked.clear();
                self.top_effect().sub = enc;
                return self.select_and_apply(EffectTask { sub: enc, ..t }, sel, block);
            }
        }
        if let Some(pk) = sel.pick {
            // "Up to N" / "exactly N": one question per pick, asked until the player stops or the limit is reached.
            if t.sub == 0 && pk.total.is_some() {
                // the running total of a pick with a total starts at 0
                self.top_effect().number = Some(0);
            }
            let (number, chosen) = (self.top_effect().number, self.top_effect().chosen);
            let next = pick_options(&self.ctx().with_number(number).with_chosen(chosen), t.player, pick_count(block, t.sub), sel, pk, block, Some(t.source));
            match next {
                None => {
                    if keeps && pick_count(block, t.sub) == 0 {
                        // nothing picked: no "that card" afterwards
                        self.top_effect().chosen = None;
                    }
                    self.count_picks(sel);
                    self.end_selection(block, t.sub)
                }
                Some((who, options)) => {
                    crate::cov::hit("pick-asked");
                    if pk.max >= 2 {
                        crate::cov::hit("pick-several");
                    }
                    if pk.min >= 2 {
                        crate::cov::hit("pick-exactly");
                    }
                    if options.len() == 1 && options[0] == Opt::No {
                        crate::cov::hit("pick-nothing-to-pick");
                    }
                    let auto = options.len() == 1 && matches!(options[0], Opt::Card(_)) && !pick_is_hidden(&self.ctx(), sel);
                    self.offer(Prompt { player: who, purpose: Purpose::Pick, options, auto });
                }
            }
            return;
        }
        let cands = self.ctx().with_chosen(self.top_effect_chosen()).candidates_for(t.player, sel, block, Some(t.source));
        if cands.is_empty() {
            if keeps {
                self.top_effect().chosen = None;
            }
            self.finish_action();
            return;
        }
        match sel.chooser {
            Chooser::All => {
                if matches!(block, Block::Remove { .. }) {
                    self.finish_action();
                    let targets = cands.into_iter().rev().filter(|&(_, handle)| !self.departure_blocked(t.player, handle, t.source, true)).collect();
                    self.resolve_destroy_group(targets, Vec::new(), GroupProtection::default());
                    return;
                }
                if let Block::Move { order: true, private, .. } = block {
                    // every card moves now, then (once any replacement question is over) each owner orders theirs
                    self.top_effect().sub = t.sub | COUNT_PHASE;
                    if *private {
                        self.move_private_batch(t, block, cands.into_iter().map(|(_, handle)| handle).collect());
                    } else {
                        for (_, h) in cands {
                            self.apply_selected(block, h, t.player, t.source);
                        }
                    }
                    return;
                }
                self.finish_action();
                for (_, h) in cands {
                    self.apply_selected(block, h, t.player, t.source);
                }
            }
            Chooser::Random => {
                let i = self.rng.below(cands.len() as u64) as usize;
                self.finish_action();
                self.top_effect().chosen = Some(cands[i].1);
                self.apply_selected(block, cands[i].1, t.player, t.source);
            }
            Chooser::SelfPlayer | Chooser::Opponent => {
                let who = if sel.chooser == Chooser::SelfPlayer { Some(t.player) } else { self.opponents(t.player).first().copied() };
                match who {
                    None => self.finish_action(),
                    Some(who) => {
                        let options = cands.into_iter().map(|(_, h)| Opt::Card(h)).collect();
                        // A lone candidate in a zone the opponent cannot see is still asked (answering it by itself would tell
                        // the opponent that exactly one card matched).
                        let auto = !pick_is_hidden(&self.ctx(), sel);
                        self.offer(Prompt { player: who, purpose: Purpose::Target, options, auto });
                    }
                }
            }
        }
    }

    /// How a play action of the ruleset is paid (effects that play a card for a cost pay the same way).
    fn play_pay(&self) -> Option<Pay> {
        self.game.0.ruleset.actions.iter().find_map(|a| if let ActionDef::Play { pay, .. } = a { Some(*pay) } else { None })
    }

    fn move_selected(&mut self, owner: usize, zone: usize, pos: usize, handle: Handle, to: usize, top: bool, face_up: bool, private: bool, reveal: bool) {
        let def = self.players[owner].zones[zone][pos].def;
        if private {
            let card = self.take_from(owner, zone, pos);
            if top {
                self.players[owner].known_top.insert(0, handle);
            } else {
                self.players[owner].known_bottom.push(handle);
            }
            self.put_at(owner, to, card, top);
        } else {
            self.move_card_with_visibility(owner, zone, pos, handle, to, top, face_up);
        }
        if reveal {
            self.mark_turn(owner, MarkKind::Revealed, def, None, owner);
        }
        if zone == self.game.0.ruleset.roles.hand && to == self.game.0.ruleset.roles.trash {
            self.hand_trashed(owner, handle, def);
        }
        if private && face_up {
            crate::cov::hit("move-face-up");
            if let Some(card) = self.players[owner].zones[to].iter_mut().find(|card| card.handle == handle) {
                card.face_up = true;
            }
        }
    }

    fn give_selected(&mut self, block: &Block, handle: Handle, controller: usize, count: u32, active_first: usize) {
        let Block::Give { rested_only, active_only, any_state, .. } = block else { unreachable!() };
        let Some((owner, zone, pos)) = self.locate(handle) else { return };
        let rs = &self.game.0.ruleset;
        let Some(ActionDef::Attach { pool, max_per_unit, .. }) = rs.attach.map(|index| &rs.actions[index]) else { return };
        let (pool, max) = (*pool, *max_per_unit as usize);
        if zone != rs.roles.board && Some(zone) != rs.roles.primary_unit {
            return;
        }
        crate::cov::hit("give-resource");
        if owner != controller {
            crate::cov::hit("give-resource-to-opponent-unit");
        }
        let matching: Vec<(Handle, bool)> = self.players[owner].zones[pool].iter().filter(|card| (!*rested_only || card.rested) && (!*active_only || !card.rested)).map(|c| (c.handle, c.rested)).collect();
        let mut given_cards: Vec<Handle> = Vec::new();
        for given in 0..count as usize {
            if self.players[owner].zones[zone][pos].attached.len() >= max {
                break;
            }
            let want_active = *any_state && given < active_first;
            let Some(index) = self.players[owner].zones[pool].iter().position(|card| (!*rested_only || card.rested) && (!*active_only || !card.rested) && (!*any_state || card.rested != want_active)) else { break };
            let mut card = self.players[owner].zones[pool].remove(index);
            given_cards.push(card.handle);
            card.rested = false;
            card.clear_temp();
            self.players[owner].zones[zone][pos].attached.push(card);
            self.given(owner, handle);
        }
        for state in [false, true] {
            let candidates: Vec<Handle> = matching.iter().filter(|(_, r)| *r == state).map(|(h, _)| *h).collect();
            let taken = candidates.iter().filter(|h| given_cards.contains(h)).copied().collect();
            self.note_resource_pick(controller, owner, PickKind::Give, candidates, taken);
        }
    }

    fn departure_blocked(&self, controller: usize, handle: Handle, source: Handle, destroy: bool) -> bool {
        let ctx = self.ctx();
        ctx.find(handle).is_some_and(|(owner, zone, pos)| ctx.blocks_departure(controller, owner, zone, &self.players[owner].zones[zone][pos], Some(source), destroy))
    }

    /// Apply a selecting block to the card it picked. `controller` is the player whose effect it is.
    fn apply_selected(&mut self, block: &Block, handle: Handle, controller: usize, source: Handle) {
        let Some((owner, zone, pos)) = self.locate(handle) else { return };
        if matches!(block, Block::Remove { .. } | Block::Move { .. }) && self.departure_blocked(controller, handle, source, matches!(block, Block::Remove { .. })) {
            return;
        }
        let is_unit_zone = self.ctx().is_unit_zone(zone);
        match block {
            Block::Remove { .. } => self.try_destroy(owner, handle, false),
            Block::Bonus { stat, amount, duration, scale, to_zero, .. } => {
                // A scaled one-shot bonus is fixed when it is given (rule 8-1-4-1).
                let amount = if *to_zero {
                    // rule 4-12: minus the value now; a value of 0 or below is left as it is (4-12-2)
                    crate::cov::hit("bonus-to-zero");
                    if !is_unit_zone {
                        return;
                    }
                    if self.game.0.ruleset.stat_fixed_zero[*stat] {
                        if let Some(until) = self.base_until(*duration, controller, owner) {
                            let origin = self.expiry_origin(until, *duration);
                            self.players[owner].zones[zone][pos].base_sets.push(StatSet { stat: *stat, value: 0, until, fixed: true, origin });
                        }
                        return;
                    }
                    let now = self.ctx().stat(owner, zone, &self.players[owner].zones[zone][pos], *stat);
                    if now <= 0 {
                        return;
                    }
                    -now
                } else {
                    match scale {
                    None => *amount,
                    Some(sc) => {
                        crate::cov::hit("bonus-scaled");
                        let (number, chosen) = match self.stack.last() {
                            Some(Task::Effect(e)) => (e.number, e.chosen),
                            _ => (None, None),
                        };
                        amount.saturating_mul(self.ctx().with_number(number).with_chosen(chosen).scale_times(controller, Some(source), sc))
                    }
                }
                };
                if is_unit_zone {
                    self.add_bonus(owner, zone, pos, *stat, amount, *duration, controller);
                }
            }
            Block::Grant { flag, also, duration, .. } => {
                crate::cov::hit(if *duration == BonusDuration::EndOfBattle { "grant-until-battle" } else { "grant-until-turn" });
                if !is_unit_zone && self.ctx().grant_zone_ok(zone, *flag, also) {
                    crate::cov::hit("grant-skip-refresh-resource");
                }
                if is_unit_zone || self.ctx().grant_zone_ok(zone, *flag, also) {
                    for f in std::iter::once(flag).chain(also.iter()) {
                        self.add_grant(owner, zone, pos, *f, *duration, controller);
                    }
                }
            }
            Block::SetRest { rested, .. } => {
                crate::cov::hit(if *rested { "block-rest" } else { "block-ready" });
                if !is_unit_zone {
                    crate::cov::hit("block-rest-ready-non-unit");
                }
                if self.game.0.ruleset.zones[zone].restable {
                    if *rested {
                        // rule 8-1-3-4: an owner's replacement effect ("if this Character would be rested by ..., ... instead") first
                        let h = self.players[owner].zones[zone][pos].handle;
                        let replaceable = is_unit_zone && !self.players[owner].zones[zone][pos].rested && self.game.0.trigger_mask & Trigger::InsteadOfRest.bit() != 0;
                        if !(replaceable && self.ask_replacement(owner, h, Leaving::Rest, 0)) {
                            self.set_rested(owner, zone, pos);
                        }
                    } else {
                        self.players[owner].zones[zone][pos].rested = false;
                    }
                }
            }
            Block::Reveal { .. } => {
                crate::cov::hit("block-reveal");
                self.reveal_for_effect(owner, zone, pos);
            }
            Block::Play { cost, on_play, rested, group_entries, .. } => {
                crate::cov::hit("play-by-effect");
                if matches!(cost, PlayCost::Pay(_)) {
                    crate::cov::hit("play-by-effect-paid");
                }
                if self.game.0.ruleset.zones[zone].visibility == Visibility::Hidden {
                    crate::cov::hit("play-by-effect-from-hidden-zone");
                }
                // "your opponent plays ... from their hand": a selector on the opponent's cards (chosen by them) has the card's owner play it
                let actor = if block.selector().is_some_and(|s| s.filter.side == Side::Opponent) { owner } else { controller };
                if actor != controller {
                    crate::cov::hit("play-by-opponent");
                }
                if owner == actor && !is_unit_zone && (!self.game.0.ruleset.select_before_resolving || self.ctx().play_affordable(actor, *cost)) {
                    if let (PlayCost::Pay(n), Some(pay)) = (cost, self.play_pay()) {
                        self.pay(actor, pay, *n);
                    }
                    if *group_entries {
                        self.ensure_entry_batch(true);
                    }
                    self.begin_groupable_entry(actor, handle, None, *on_play, *rested, *group_entries);
                }
            }
            Block::Invoke { main: Some(_) } => self.invoke_effect(controller, handle, Trigger::OnPlay),
            Block::Detach { count, .. } => self.detach(owner, zone, pos, *count),
            Block::Give { count, any_state, .. } => {
                let active_first = if *any_state { match self.stack.last() { Some(Task::Effect(e)) => e.number.unwrap_or(0).max(0) as usize, _ => 0 } } else { 0 };
                self.give_selected(block, handle, controller, *count, active_first);
            }
            Block::Move { to, top, face_up, private, reveal, order, .. } => {
                crate::cov::hit(if *top { "move-to-top" } else { "move" });
                if self.game.0.ruleset.zones[zone].visibility == Visibility::Hidden {
                    crate::cov::hit("move-from-hidden-zone");
                }
                // a card removed from the field by an effect: a replacement effect of its owner may apply first (rule 8-1-3-4)
                if is_unit_zone && self.ask_replacement(owner, handle, Leaving::Move { to: *to, top: *top, face_up: *face_up, private: *private, reveal: *reveal }, 0) {
                    return;
                }
                let ordered_payment = matches!(self.stack.last(), Some(Task::Effect(task)) if task.stage == 3)
                    || matches!(self.stack.last(), Some(Task::AttackPayment { .. }));
                let private_single = *private && !*order && !ordered_payment && self.game.0.ruleset.reveal_ordered_hand_moves;
                self.move_selected(owner, zone, pos, handle, *to, *top, *face_up, *private, *reveal || private_single);
            }
            Block::SetBase { stat, duration, copy: Some(CopyFrom::EachOther), .. } => {
                // the second card of the pair: each takes the other's base value as it is now (rules 4-9-2, 4-9-2-1)
                if let [a, b] = self.picked.as_slice() {
                    let (a, b) = (*a, *b);
                    let base = |st: &State, h: Handle| st.locate(h).filter(|(_, z, _)| st.ctx().is_unit_zone(*z)).map(|(o, z, i)| (o, z, i, st.ctx().base_value(o, z, &st.players[o].zones[z][i], *stat)));
                    if let (Some((ao, az, source_index, av)), Some((bo, bz, bi, bv))) = (base(self, a), base(self, b)) {
                        crate::cov::hit("set-base-swapped");
                        if let (Some(until_a), Some(until_b)) = (self.base_until(*duration, controller, ao), self.base_until(*duration, controller, bo)) {
                            let origin_a = self.expiry_origin(until_a, *duration);
                            let origin_b = self.expiry_origin(until_b, *duration);
                            self.players[ao].zones[az][source_index].base_sets.push(StatSet::base(*stat, bv, until_a, origin_a));
                            self.players[bo].zones[bz][bi].base_sets.push(StatSet::base(*stat, av, until_b, origin_b));
                        }
                    }
                }
            }
            Block::SetBase { stat, value, duration, .. } => {
                crate::cov::hit("set-base");
                if is_unit_zone {
                    if let Some(until) = self.base_until(*duration, controller, owner) {
                        let origin = self.expiry_origin(until, *duration);
                        self.players[owner].zones[zone][pos].base_sets.push(StatSet::base(*stat, *value, until, origin));
                    }
                }
            }
            // a selection only remembers the card ("that card", set by the pick)
            Block::Select { .. } => crate::cov::hit("select"),
            Block::TurnFace { up, .. } => {
                crate::cov::hit(if *up { "turn-face-up" } else { "turn-face-down" });
                if self.game.0.ruleset.zones[zone].damage.is_some() {
                    self.set_card_face(owner, zone, pos, *up);
                }
            }
            _ => unreachable!("not a selecting block"),
        }
    }

    /// Move a card to a zone by effect: it loses temporary effects, its attached cards return (rule 6-5-5-4), and a card leaving
    /// a unit zone fires `on-leave`.
    fn move_card(&mut self, owner: usize, zone: usize, pos: usize, handle: Handle, to: usize, top: bool) {
        self.move_card_with_visibility(owner, zone, pos, handle, to, top, false);
    }

    fn move_card_with_visibility(&mut self, owner: usize, zone: usize, pos: usize, handle: Handle, to: usize, top: bool, face_up: bool) {
        let leaving = if self.ctx().is_unit_zone(zone) {
            let destination = if zone == to { to } else { self.zone_with_room(owner, to) };
            self.departure_reactions(owner, handle, self.players[owner].zones[zone][pos].def, destination, face_up)
        } else {
            Vec::new()
        };
        let mut inst = self.take_from(owner, zone, pos);
        inst.rested = false;
        inst.clear_temp();
        let back = std::mem::take(&mut inst.attached);
        self.return_cards(owner, back);
        let destination = self.put_moved(owner, zone, to, inst, top);
        if face_up {
            crate::cov::hit("move-face-up");
            if self.game.0.ruleset.zones[destination].visibility != Visibility::Public
                && let Some(index) = self.players[owner].zones[destination].iter().position(|card| card.handle == handle)
            {
                self.set_card_face(owner, destination, index, true);
            }
        }
        self.queued.extend(leaving);
    }

    /// The current value of `stat` on the card a `set-base` copies (`None` when there is no such card on the field).
    fn copied_stat(&self, t: EffectTask, from: CopyFrom, stat: usize) -> Option<i64> {
        let h = match from {
            CopyFrom::EachOther => return None,
            CopyFrom::ThatCard => t.chosen?,
            CopyFrom::AttackingUnit => self.stack.iter().rev().find_map(|x| match x {
                Task::Battle { source, .. } => Some(*source),
                _ => None,
            })?,
            CopyFrom::OpponentPrimaryUnit => {
                let lz = self.game.0.ruleset.roles.primary_unit?;
                let o = *self.opponents(t.player).first()?;
                self.players[o].zones[lz].first()?.handle
            }
        };
        let (o, z, i) = self.locate(h)?;
        let ctx = self.ctx();
        ctx.is_unit_zone(z).then(|| ctx.stat(o, z, &self.players[o].zones[z][i], stat))
    }

    /// Where a base value set for `duration` ends: a turn number, or (until the end of the battle) the battle marker, `None` when no
    /// battle is under way (the effect then has no effect, as for a bonus).
    pub(crate) fn base_until(&self, duration: BonusDuration, controller: usize, owner: usize) -> Option<u32> {
        if duration == BonusDuration::EndOfBattle {
            return self.stack.iter().any(|t| matches!(t, Task::Battle { .. })).then_some(BASE_UNTIL_BATTLE);
        }
        Some(self.expiry_turn(duration, controller, owner))
    }

    /// See [`Ctx::expiry_turn`].
    pub(crate) fn expiry_turn(&self, duration: BonusDuration, controller: usize, owner: usize) -> u32 {
        self.ctx().expiry_turn(duration, controller, owner)
    }

    /// The attack of `attacker` dealt damage to `defender` (cards left the damage zone, or the defender lost): `on-hit`.
    fn fire_hit(&mut self, defender: usize, attacker: Handle) {
        if self.game.0.trigger_mask & Trigger::OnHit.bit() == 0 {
            return;
        }
        let _ = defender;
        if let Some((o, z, i)) = self.locate(attacker) {
            let d = self.players[o].zones[z][i].def;
            if self.ctx().is_unit_zone(z) {
                self.fire_event(Trigger::OnHit, o, attacker, d, false);
            }
        }
    }

    /// Rest a card; a unit that was active sets off its `on-rested` effects.
    fn set_rested(&mut self, o: usize, z: usize, i: usize) {
        let c = &mut self.players[o].zones[z][i];
        let was = c.rested;
        c.rested = true;
        let (h, d) = (c.handle, c.def);
        if !was && self.ctx().is_unit_zone(z) {
            self.fire_event(Trigger::OnRested, o, h, d, false);
        }
    }

    /// Put a stat bonus on a card. An `until-end-of-battle` bonus needs a battle in progress (an attack
    /// waiting on the queue); with none it has no effect. `controller` is the player whose effect gives it.
    fn add_bonus(&mut self, owner: usize, zone: usize, pos: usize, stat: usize, amount: i64, duration: BonusDuration, controller: usize) {
        match duration {
            BonusDuration::EndOfTurn => {
                let until = self.expiry_turn(duration, controller, owner);
                if let Some(origin) = self.expiry_origin(until, duration) {
                    self.players[owner].zones[zone][pos].lasting_mods.push((stat, amount, until, Some(origin)));
                } else {
                    self.players[owner].zones[zone][pos].mods.push((stat, amount));
                }
            }
            BonusDuration::EndOfBattle => {
                if self.stack.iter().any(|t| matches!(t, Task::Battle { .. })) {
                    self.players[owner].zones[zone][pos].battle_mods.push((stat, amount));
                }
            }
            d => {
                crate::cov::hit("bonus-lasting");
                let until = self.expiry_turn(d, controller, owner);
                let origin = self.expiry_origin(until, d);
                self.players[owner].zones[zone][pos].lasting_mods.push((stat, amount, until, origin));
            }
        }
    }

    /// Give a unit a keyword flag for a while. An `until-end-of-battle` grant needs a battle in progress.
    fn add_grant(&mut self, owner: usize, zone: usize, pos: usize, flag: usize, duration: BonusDuration, controller: usize) {
        match duration {
            BonusDuration::EndOfTurn => {
                let until = self.expiry_turn(duration, controller, owner);
                if let Some(origin) = self.expiry_origin(until, duration) {
                    self.players[owner].zones[zone][pos].lasting_grants.push((flag, until, Some(origin)));
                } else {
                    self.players[owner].zones[zone][pos].grants.push((flag, false));
                }
            }
            BonusDuration::EndOfBattle => {
                if self.stack.iter().any(|t| matches!(t, Task::Battle { .. })) {
                    self.players[owner].zones[zone][pos].grants.push((flag, true));
                }
            }
            d => {
                crate::cov::hit("grant-lasting");
                let until = self.expiry_turn(d, controller, owner);
                let origin = self.expiry_origin(until, d);
                self.players[owner].zones[zone][pos].lasting_grants.push((flag, until, origin));
            }
        }
    }

    /// The battle is over: its temporary bonuses, granted flags and rules on the players end.
    fn end_battle_bonuses(&mut self) {
        let game = self.game.0.clone();
        // an effect kept for the end of this battle that did not run (the ruleset has no end-of-battle step) is forgotten with it
        for pl in &mut self.players {
            pl.delayed.retain(|d| d.at(&game) != DelayedAt::EndOfBattle);
        }
        for pl in &mut self.players {
            pl.rules.retain(|r| !matches!(&game.cards[r.def].effects[r.effect].actions[r.action], Block::PlayerRule { duration: BonusDuration::EndOfBattle, .. }));
        }
        for pl in &mut self.players {
            for z in &mut pl.zones {
                for c in z {
                    c.battle_mods.clear();
                    c.grants.retain(|(_, battle)| !*battle);
                    c.base_sets.retain(|set| set.until != BASE_UNTIL_BATTLE);
                }
            }
        }
    }

    /// Return up to `count` of the cards attached to a unit (the most recently attached first) to its
    /// owner's pool.
    fn detach(&mut self, owner: usize, zone: usize, pos: usize, count: u32) {
        let host = &mut self.players[owner].zones[zone][pos];
        let keep = host.attached.len().saturating_sub(count as usize);
        let back: Vec<CardInst> = host.attached.drain(keep..).collect();
        self.return_cards(owner, back);
    }

    fn exec_block(&mut self, t: EffectTask, block: &Block) {
        let game = self.game.0.clone();
        let roles = game.ruleset.roles;
        if t.sub & GIVE_PICK != 0 && matches!(block, Block::Give { up_to: true, .. }) {
            let options = give_rested_options(&self.ctx(), &t, block);
            if options.is_empty() {
                self.top_effect().sub &= 63;
            } else {
                self.offer(Prompt { player: t.player, purpose: Purpose::Pick, options, auto: true });
            }
            return;
        }
        if give_from_pool_choice(block, false) && t.sub == 1 {
            let options = pool_give_options(&self.ctx(), block, t.chosen);
            if options.is_empty() {
                self.picked.clear();
                self.finish_action();
            } else {
                self.offer(Prompt { player: t.player, purpose: Purpose::Pick, options, auto: true });
            }
            return;
        }
        if matches!(block, Block::Give { up_to: true, .. }) && t.sub & GIVE_AMOUNT != 0 {
            let options = give_amount_options(&self.ctx(), &t, block);
            self.offer(Prompt { player: t.player, purpose: Purpose::HowMany, options, auto: true });
            return;
        }
        if let Block::Give { sel, any_state: true, up_to: false, .. } = block {
            if sel.filter.side != Side::Any && t.sub & GIVE_ASKED == 0 {
                match give_state_range(&self.ctx(), t.player, block) {
                    None => self.finish_action(),
                    Some((lo, hi)) if lo == hi => {
                        let top = self.top_effect();
                        top.number = Some(lo as i64);
                        top.sub = GIVE_ASKED;
                    }
                    Some((lo, hi)) => {
                        crate::cov::hit("give-state-asked");
                        let options = (lo..=hi).map(Opt::Mode).collect();
                        self.offer(Prompt { player: t.player, purpose: Purpose::HowMany, options, auto: false });
                    }
                }
                return;
            }
        }
        if let Some(sel) = block.active_selector(t.sub) {
            self.select_and_apply(t, sel, block);
            return;
        }
        match block {
            Block::Draw { up_to: true, who, .. } if self.who_players(*who, t.player).first() == Some(&t.player) && self.ctx().no_draw(t.player) => self.finish_action(),
            Block::Draw { up_to: true, .. } => match how_many_options(&self.ctx(), t.player, block, t.sub, game.cards[t.def].kind) {
                // Rule 4-5-4: before each card the player may end the draw.
                None => self.finish_action(),
                Some((who, options)) => {
                    crate::cov::hit("draw-up-to-asked");
                    self.offer(Prompt { player: who, purpose: Purpose::HowMany, options, auto: false });
                }
            },
            Block::AddToDamage { up_to: true, .. } | Block::AddResources { up_to: true, .. } | Block::SetResources { up_to: true, .. } | Block::Mill { up_to: true, .. } | Block::TakeBuffer { up_to: true, .. } => {
                // Rule 4-8-1: the number (0 to N) is chosen just before the effect is carried out. Counts are open information
                // (3-1-4), so offering only as many as there are cards shows nothing hidden.
                match how_many_options(&self.ctx(), t.player, block, t.sub, game.cards[t.def].kind) {
                    None => self.finish_action(),
                    Some((who, options)) => {
                        crate::cov::hit("how-many-asked");
                        self.offer(Prompt { player: who, purpose: Purpose::HowMany, options, auto: false });
                    }
                }
            }
            Block::AddResources { count, rested, who, .. } => {
                for p in self.who_players(*who, t.player) {
                    self.add_resources(p, *count, *rested);
                }
                self.finish_action();
            }
            Block::Mill { count, who, amount, remember, .. } => {
                let count = match amount {
                    Some(a) => self.effect_amount(&t, a).clamp(0, 1000) as u32,
                    None => *count,
                };
                let top = self.players[t.player].zones[roles.library].first().map(|c| c.handle);
                for p in self.who_players(*who, t.player) {
                    self.mill(p, count);
                }
                self.finish_action();
                if *remember {
                    // "the trashed card": the card that went from the top of the deck to the trash (nothing if the deck was empty)
                    crate::cov::hit("mill-remember");
                    self.top_effect().chosen = top.filter(|&h| self.locate(h).is_some_and(|(o, z, _)| o == t.player && z == roles.trash));
                }
            }
            Block::SetNumber { amount } => {
                crate::cov::hit("set-number");
                let n = self.effect_amount(&t, amount);
                self.top_effect().number = Some(n);
                self.finish_action();
            }
            Block::TakeBuffer { count, bottom, to, who, keep, .. } => {
                crate::cov::hit("block-take-life");
                for p in self.who_players(*who, t.player) {
                    if let Some(dz) = game.ruleset.damage_zone {
                        if self.ctx().buffer_to_hand_barred(t.player, p, dz, *to) {
                            crate::cov::hit("player-rule-no-life-to-hand");
                            continue;
                        }
                    }
                    let left = game.ruleset.damage_zone.map_or(0, |dz| self.players[p].zones[dz].len() as u32);
                    let count = (*count).min(left.saturating_sub(*keep));
                    for _ in 0..count {
                        self.take_buffer(p, *bottom, *to);
                    }
                }
                self.finish_action();
            }
            Block::ExtraTurn => {
                crate::cov::hit("block-extra-turn");
                // only the active player's extra turn is ever taken (`begin_next_turn`), and it pushes every later turn back by one
                if t.player == self.active && self.players[t.player].extra_turns < 100 {
                    self.postpone_opponent_deadlines_for_extra_turn();
                }
                let c = &mut self.players[t.player].extra_turns;
                *c = c.saturating_add(1).min(100);
                self.finish_action();
            }
            Block::Shuffle { who } => {
                crate::cov::hit("block-shuffle");
                for p in self.who_players(*who, t.player) {
                    self.shuffle_zone(p, roles.library);
                }
                self.finish_action();
            }
            Block::Draw { count, who, amount, .. } => {
                let count = match amount {
                    Some(a) => {
                        crate::cov::hit("draw-amount");
                        self.effect_amount(&t, a).clamp(0, 1000) as u32
                    }
                    None => *count,
                };
                for p in self.who_players(*who, t.player) {
                    if p == t.player && self.ctx().no_draw(p) {
                        crate::cov::hit("player-rule-no-draw");
                        continue;
                    }
                    for _ in 0..count {
                        if !self.draw_by_effect(p) {
                            break;
                        }
                    }
                }
                if self.result.is_none() {
                    self.finish_action();
                }
            }
            Block::Damage { counter, amount, who } => {
                // the action is over before the damage is dealt: a replacement effect of the damaged player (rule 8-1-3-4) may wait on
                // the queue above this effect
                self.finish_action();
                for p in self.who_players(*who, t.player) {
                    match counter {
                        Some(c) => {
                            let v = self.players[p].counters[*c].saturating_sub(*amount);
                            self.set_counter(p, *c, v);
                        }
                        None => self.deal_damage_by(p, (*amount).min(1000) as u32, false, t.player, None),
                    }
                }
            }
            Block::AddToDamage { from, count, face_up, who, .. } => {
                for p in self.who_players(*who, t.player) {
                    self.add_to_damage(p, *from, *count, *face_up);
                }
                self.finish_action();
            }
            Block::DiscardTo { keep, who } => {
                // the first named player (turn order) whose hand still holds more than `keep` discards one card; the answer comes
                // back to this block, which asks again until every hand is down to `keep` (hands only shrink meanwhile)
                let next = self.who_players(*who, t.player).into_iter().find(|&p| self.players[p].zones[roles.hand].len() > *keep as usize);
                match next {
                    None => self.finish_action(),
                    Some(p) => {
                        crate::cov::hit("discard-to-asked");
                        self.offer(Prompt {
                            player: p,
                            purpose: Purpose::Discard,
                            options: self.players[p].zones[roles.hand].iter().map(|c| Opt::Card(c.handle)).collect(),
                            auto: true,
                        });
                    }
                }
            }
            Block::Remember => {
                crate::cov::hit("remember");
                if let Some(h) = t.chosen {
                    self.memories.retain(|(s, _)| *s != t.source);
                    self.memories.push((t.source, h));
                }
                self.finish_action();
            }
            Block::RecallAttached => {
                crate::cov::hit("recall-attached");
                let n = self.memories.iter().find(|(s, _)| *s == t.source).and_then(|(_, h)| self.locate(*h)).filter(|&(_, z, _)| self.ctx().is_unit_zone(z)).map_or(0, |(o, z, i)| self.players[o].zones[z][i].attached.len());
                self.top_effect().number = Some(n as i64);
                self.finish_action();
            }
            Block::Win => {
                // rule 1-2-5: the player wins while the effect is processed, and the game ends
                crate::cov::hit("win");
                self.finish_action();
                self.end_game(Some(t.player), EndReason::Effect);
            }
            Block::DrawTo { keep, who } => {
                for p in self.who_players(*who, t.player) {
                    if p == t.player && self.ctx().no_draw(p) {
                        continue;
                    }
                    while self.players[p].zones[roles.hand].len() < *keep as usize {
                        crate::cov::hit("draw-to");
                        if !self.draw_by_effect(p) {
                            break;
                        }
                    }
                }
                if self.result.is_none() {
                    self.finish_action();
                }
            }
            block @ Block::BlindHand { .. } => {
                let Some(prompt) = blind_hand_prompt(&self.ctx(), t.player, t.sub, block) else {
                    self.top_effect().chosen = None;
                    self.finish_action();
                    return;
                };
                self.offer(prompt);
            }
            Block::Discard { count, who, random, amount } => {
                let count = match amount {
                    Some(a) => self.effect_amount(&t, a).clamp(0, 1000) as u32,
                    None => *count,
                };
                let random = *random;
                if count == 0 {
                    // "the same number" when nothing was counted: nothing to trash
                    self.finish_action();
                    return;
                }
                // Each target in turn order discards `count` cards; `sub` counts them all.
                let targets = self.who_players(*who, t.player);
                let idx = (t.sub / count) as usize;
                if idx >= targets.len() {
                    self.finish_action();
                    return;
                }
                let p = targets[idx];
                let hand_len = self.players[p].zones[roles.hand].len();
                if hand_len == 0 {
                    // nothing left to discard for this player: on to the next one
                    self.top_effect().sub = (idx as u32 + 1) * count;
                } else if random {
                    let i = self.rng.below(hand_len as u64) as usize;
                    let c = self.take_from(p, roles.hand, i);
                    let (h, d) = (c.handle, c.def);
                    self.put_in(p, roles.trash, c);
                    self.top_effect().sub += 1;
                    self.hand_trashed(p, h, d);
                } else {
                    self.offer(Prompt {
                        player: p,
                        purpose: Purpose::Discard,
                        options: self.players[p].zones[roles.hand].iter().map(|c| Opt::Card(c.handle)).collect(),
                        auto: true,
                    });
                }
            }
            Block::Detach { count, target } => match target {
                DetachTarget::SelfCard => {
                    if let Some((o, z, i)) = self.locate(t.source) {
                        if self.ctx().is_unit_zone(z) {
                            self.detach(o, z, i, *count);
                        }
                    }
                    self.finish_action();
                }
                DetachTarget::Chosen(_) => unreachable!("a chosen detach is a selecting block"),
            },
            Block::MoveSelf { to, top, from: Some(fz) } => {
                self.finish_action();
                // the card itself out of a zone that is not the field (its owner's trash): rule 3-1-6 does not apply to the text
                // that names it there ("add this card to your hand")
                if let Some((o, z, i)) = self.locate(t.source) {
                    if o == t.player && z == *fz {
                        crate::cov::hit("move-self-from-zone");
                        self.top_effect().chosen = Some(t.source);
                        self.move_card(o, z, i, t.source, *to, *top);
                    }
                }
            }
            Block::MoveSelf { to, top, from: None } => {
                self.finish_action();
                let primary_unit = game.ruleset.roles.primary_unit;
                if let Some((o, z, i)) = self.locate(t.source) {
                    // only from the field, never the leader zone (a Leader stays in its area)
                    if o == t.player && self.ctx().is_unit_zone(z) && Some(z) != primary_unit {
                        crate::cov::hit("move-self");
                        self.top_effect().chosen = Some(t.source);
                        if !self.ask_replacement(o, t.source, Leaving::Move { to: *to, top: *top, face_up: false, private: false, reveal: false }, 0) {
                            self.move_card(o, z, i, t.source, *to, *top);
                        }
                    }
                }
            }
            Block::Choose { modes, opponent } => {
                // The chooser is asked even when an option would do nothing (each option is a legal choice; nothing hidden is
                // learned from the question, which lists every option every time).
                let who = if *opponent { self.opponents(t.player).first().copied() } else { Some(t.player) };
                match who {
                    None => {
                        let top = self.top_effect();
                        top.action = modes.first().copied().unwrap_or(top.action + 1);
                    }
                    Some(who) => {
                        crate::cov::hit(if *opponent { "choose-one-by-opponent" } else { "choose-one" });
                        let options = (0..modes.len()).map(Opt::Mode).collect();
                        self.offer(Prompt { player: who, purpose: Purpose::ChooseOne, options, auto: false });
                    }
                }
            }
            Block::Jump { to } => {
                let top = self.top_effect();
                top.action = *to;
                top.sub = 0;
            }
            Block::Delayed { end, at } => {
                // Rule 6-6-1-2: kept until the end of this turn, with the effect's own card and "that card" as they are now. Or (rule
                // 7-1-5-2) until the end of the battle in progress, or (rule 6-5-1) until the start of a player's next Main Phase.
                crate::cov::hit("delayed-kept");
                let turn = match at {
                    DelayedAt::EndOfTurn | DelayedAt::EndOfBattle => self.turn,
                    DelayedAt::MainStart(who) => {
                        let seat = if *who == Who::SelfPlayer { Some(t.player) } else { self.opponents(t.player).first().copied() };
                        seat.map_or(0, |s| self.ctx().next_turn_of(s))
                    }
                };
                let d = DelayedRef { def: t.def, effect: t.effect, action: t.action, source: t.source, chosen: t.chosen, turn };
                let (src, _) = d.binds(&game);
                // An effect about its own card that has already left the field has nothing to act on (rule 3-1-6).
                let source_ok = !src || self.locate(t.source).is_some_and(|(_, z, _)| self.ctx().is_unit_zone(z));
                // with no battle under way there is no end of the battle to wait for
                let at_ok = match at {
                    DelayedAt::EndOfBattle => self.stack.iter().any(|x| matches!(x, Task::Battle { .. })),
                    DelayedAt::MainStart(_) => turn != 0,
                    DelayedAt::EndOfTurn => true,
                };
                if source_ok && at_ok {
                    self.players[t.player].delayed.push(d);
                }
                let top = self.top_effect();
                top.action = *end;
                top.sub = 0;
            }
            Block::If { conditions, end } => {
                // "... if ...": only this part depends on the condition (rule 4-10-1); the effect goes on after it either way
                if self.checks_hold(&t, conditions) {
                    crate::cov::hit("if-passed");
                    self.finish_action();
                } else {
                    crate::cov::hit("if-failed");
                    let top = self.top_effect();
                    top.action = *end;
                    top.sub = 0;
                }
            }
            Block::May { .. } => {
                crate::cov::hit("may-asked");
                let (who, options) = may_options(&self.ctx(), &t, block, |c| self.checks_hold(&t, std::slice::from_ref(c)));
                if who != t.player {
                    crate::cov::hit("may-asked-opponent");
                }
                // a lone No (the optional part cannot be done now: public counts) needs no answer
                let auto = options.len() == 1;
                self.offer(Prompt { player: who, purpose: Purpose::May, options, auto });
            }
            Block::Stop => {
                let n = game.cards[t.def].effects[t.effect].actions.len();
                let top = self.top_effect();
                top.action = n;
                top.sub = 0;
            }
            Block::Check { conditions } => {
                // Rules 4-10-1, 4-10-2: a failed "if" stops the rest of the effect's text.
                if self.checks_hold(&t, conditions) {
                    crate::cov::hit("check-passed");
                    self.finish_action();
                } else {
                    crate::cov::hit("check-stopped");
                    let n = game.cards[t.def].effects[t.effect].actions.len();
                    let top = self.top_effect();
                    top.action = n;
                    top.sub = 0;
                }
            }
            Block::CancelAction => {
                // Find the nearest attack under this effect; drop it and the windows above it.
                if let Some(bi) = self.stack.iter().rposition(|x| matches!(x, Task::Battle { .. })) {
                    let above = self.stack.split_off(bi + 1);
                    self.stack.pop(); // the attack itself
                    self.end_battle_bonuses();
                    self.stack.extend(above.into_iter().filter(|x| !matches!(x, Task::Window { .. })));
                }
                self.finish_action();
            }
            Block::Bonus { target, .. } | Block::Grant { target, .. } | Block::SetBase { target, .. } => {
                let unit = match target {
                    BonusTarget::AttackedUnit => self.stack.iter().rev().find_map(|x| match x {
                        Task::Battle { target: TargetRef::Unit(h), .. } => Some(Some(*h)),
                        Task::Battle { .. } => Some(None),
                        _ => None,
                    }),
                    BonusTarget::AttackingUnit => self.stack.iter().rev().find_map(|x| match x {
                        Task::Battle { source, .. } => Some(Some(*source)),
                        _ => None,
                    }),
                    BonusTarget::SelfCard => Some(self.locate(t.source).filter(|(o, _, _)| *o == t.player).map(|_| t.source)),
                    BonusTarget::ThatCard => {
                        crate::cov::hit("target-that-card");
                        Some(t.chosen)
                    }
                    BonusTarget::Chosen(_) => unreachable!("a chosen target is a selecting block"),
                };
                // a bonus scaled by "that card" (the revealed card) reads it before this step makes its target "that card"
                let reads_that = matches!(block, Block::Bonus { scale: Some(Scale { by: Amount::ThatCard(_), .. }), .. });
                if reads_that {
                    if let Some(Some(h)) = unit {
                        self.apply_selected(block, h, t.player, t.source);
                    }
                    if !matches!(target, BonusTarget::ThatCard) {
                        self.top_effect().chosen = unit.flatten();
                    }
                    self.finish_action();
                    return;
                }
                if !matches!(target, BonusTarget::ThatCard) {
                    self.top_effect().chosen = unit.flatten();
                }
                if let Block::SetBase { stat, copy: Some(from), duration, .. } = block {
                    // "becomes the same as ...'s power": the other card's value now (one-shot reading, rule 8-1-4-1); no card, no change
                    let v = self.copied_stat(t, *from, *stat);
                    if let (Some(Some(h)), Some(v)) = (unit, v) {
                        if let Some((o, z, i)) = self.locate(h) {
                            if self.ctx().is_unit_zone(z) {
                                crate::cov::hit("set-base-copied");
                                if let Some(until) = self.base_until(*duration, t.player, o) {
                                    let origin = self.expiry_origin(until, *duration);
                                    self.players[o].zones[z][i].base_sets.push(StatSet::base(*stat, v, until, origin));
                                }
                            }
                        }
                    }
                    self.finish_action();
                    return;
                }
                if let Some(Some(h)) = unit {
                    self.apply_selected(block, h, t.player, t.source);
                }
                self.finish_action();
            }
            Block::Search { filter, .. } => {
                let options = search_options(&self.ctx(), t.player, filter);
                // Always asked, even when nothing matches (the only option is then "take none"), so that
                // neither the opponent nor the log learns whether the library held a matching card.
                self.offer(Prompt { player: t.player, purpose: Purpose::Search, options, auto: false });
            }
            Block::LookTop { count_up_to: true, .. } if t.sub == 0 => {
                // "Look at up to N cards": the number (0 to N) is chosen just before the look (rule 4-8-1). Counts are open
                // information (3-1-4), so offering only as many as the deck holds shows nothing hidden.
                match how_many_options(&self.ctx(), t.player, block, t.sub, game.cards[t.def].kind) {
                    None => self.finish_action(),
                    Some((who, options)) => {
                        crate::cov::hit("look-up-to-asked");
                        self.offer(Prompt { player: who, purpose: Purpose::HowMany, options, auto: false });
                    }
                }
            }
            Block::LookTop { filter, take, optional, reveal, .. } => match look_phase(t.sub) {
                LookPhase::Take(k) => {
                    let remaining = look_remaining(&self.ctx(), t.player, block, t.number, k);
                    if let Some(audit) = &mut self.audit {
                        audit.seen[t.player].extend(self.players[t.player].zones[roles.library].iter().take(remaining).map(|c| c.handle));
                    }
                    if k == 0 && deferred_look(&game.ruleset, block) {
                        self.picked.clear();
                        let owner = &mut self.players[t.player];
                        let known = remaining.max(owner.known_top.len());
                        owner.known_top = owner.zones[roles.library].iter().take(known).map(|card| card.handle).collect();
                        self.refresh_known(t.player);
                    }
                    if *reveal && k == 0 {
                        // revealed to every player (rule 11-2-2: until the effect is over, or until they move)
                        crate::cov::hit("look-revealed");
                        for index in 0..remaining {
                            self.reveal_for_effect(t.player, roles.library, index);
                        }
                    }
                    let options = if k < *take && remaining > 0 { look_take_options(&self.ctx(), t.player, block, t.number, k) } else { Vec::new() };
                    if options.is_empty() {
                        self.look_rest(remaining);
                        return;
                    }
                    if k > 0 {
                        crate::cov::hit("look-take-several");
                    }
                    // A filtered or "up to" look is always asked (never auto-answered when nothing matches, see Search).
                    let auto = !(filter.is_some() || *optional);
                    self.offer(Prompt { player: t.player, purpose: Purpose::TakeTop, options, auto });
                }
                LookPhase::Bottom(left) => {
                    let options = order_options(&self.ctx(), t.player, left as usize);
                    self.offer(Prompt { player: t.player, purpose: Purpose::BottomOrder, options, auto: true });
                }
                LookPhase::End(_) => self.offer(Prompt { player: t.player, purpose: Purpose::PlaceEnd, options: vec![Opt::Yes, Opt::No], auto: false }),
                LookPhase::Arrange(m, left) => {
                    let options = arrange_options(&self.ctx(), t.player, m, left);
                    self.offer(Prompt { player: t.player, purpose: Purpose::TopOrder, options, auto: false });
                }
            },
            Block::RevealTop { from_buffer: true, .. } => {
                // the top Life card, shown to both players until the effect is over (rule 11-2-2); one already face up stays so
                crate::cov::hit("reveal-top-life");
                let top = game.ruleset.damage_zone.and_then(|zone| self.players[t.player].zones[zone].first().map(|card| (zone, card.handle)));
                if let Some((zone, handle)) = top {
                    if self.reveal_for_effect(t.player, zone, 0) && !game.ruleset.scoped_reveals {
                        self.revealed_buffer.push(handle);
                    }
                }
                self.top_effect().chosen = top.map(|(_, handle)| handle);
                self.finish_action();
            }
            Block::RevealTop { count, remember, theirs, .. } => {
                crate::cov::hit("block-reveal-top");
                let p = if *theirs { self.opponents(t.player).first().copied() } else { Some(t.player) };
                if let Some(p) = p {
                    if *theirs {
                        crate::cov::hit("reveal-top-opponent");
                    }
                    let count = (*count as usize).min(self.players[p].zones[roles.library].len());
                    for index in 0..count {
                        self.reveal_for_effect(p, roles.library, index);
                    }
                    if *remember {
                        crate::cov::hit("reveal-top-remembered");
                        let top = self.players[p].zones[roles.library].first().map(|c| c.handle);
                        self.top_effect().chosen = top;
                    }
                }
                self.finish_action();
            }
            Block::RetargetThat => {
                self.finish_action();
                let me = t.player;
                if let (Some(h), Some(bi)) = (t.chosen, self.stack.iter().rposition(|x| matches!(x, Task::Battle { .. }))) {
                    let ok = self.locate(h).is_some_and(|(o, z, _)| {
                        let fighting = z == game.ruleset.roles.board || Some(z) == game.ruleset.roles.primary_unit;
                        fighting && matches!(&self.stack[bi], Task::Battle { player, .. } if *player != o)
                    });
                    if ok {
                        crate::cov::hit("retarget");
                        let held = self.target_held_blocker(match &self.stack[bi] { Task::Battle { action, .. } => *action, _ => 0 }, TargetRef::Unit(h));
                        if let Task::Battle { target, held_blocker, .. } = &mut self.stack[bi] {
                            *target = TargetRef::Unit(h);
                            *held_blocker = held;
                        }
                    }
                }
                let _ = me;
            }
            Block::Peek { .. } => {
                let options = peek_options(&self.ctx(), t.player, block);
                if options.is_empty() {
                    self.finish_action();
                } else {
                    crate::cov::hit("peek");
                    self.offer(Prompt { player: t.player, purpose: Purpose::Peek, options, auto: false });
                }
            }
            Block::ChooseNumber { min, max } => {
                crate::cov::hit("choose-number-asked");
                let options = (*min as usize..=*max as usize).map(Opt::Mode).collect();
                self.offer(Prompt { player: t.player, purpose: Purpose::ChooseNumber, options, auto: false });
            }
            Block::LookBuffer { .. } => {
                if t.sub == 0 {
                    let options = look_buffer_options(&self.ctx(), t.player, &game.cards[t.def].effects[t.effect].actions[t.action]);
                    if options.len() <= 1 {
                        self.finish_action();
                    } else {
                        self.offer(Prompt { player: t.player, purpose: Purpose::LookBuffer, options, auto: false });
                    }
                } else {
                    match buffer_place_options(&self.ctx(), t.player, t.sub) {
                        Some(options) => self.offer(Prompt { player: t.player, purpose: Purpose::BufferPlace, options, auto: false }),
                        None => self.finish_action(),
                    }
                }
            }
            Block::ArrangeBuffer { .. } => {
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                match arrange_buffer_options(&self.ctx(), t.player, block, t.sub) {
                    Some((purpose, options)) => {
                        crate::cov::hit("arrange-life");
                        self.offer(Prompt { player: t.player, purpose, options, auto: false });
                    }
                    None => self.finish_action(),
                }
            }
            Block::RemoveThat { require_success } => {
                match (*require_success, t.sub) {
                    (true, 0) => self.top_effect().sub = 1,
                    (true, 1) => {
                        let task = self.top_effect();
                        task.action = game.cards[t.def].effects[t.effect].actions.len();
                        task.sub = 0;
                        return;
                    }
                    (true, _) => {
                        self.finish_action();
                        return;
                    }
                    (false, _) => self.finish_action(),
                }
                if let Some((o, z, i)) = t.chosen.and_then(|h| self.locate(h)) {
                    let ctx = self.ctx();
                    let inst = &self.players[o].zones[z][i];
                    let theirs = o != t.player && ctx.opponents(o).contains(&t.player);
                    // the same protections a `remove` pick respects (rule 1-3-3)
                    let src = ctx.find(t.source).map(|(so, sz, si)| (so, sz, &self.players[so].zones[sz][si]));
                    let protected = ctx.has_flag(o, z, inst, FlagMeaning::CannotBeDestroyedByEffects)
                        || ctx.protected_vs(o, z, inst, FlagMeaning::CannotBeDestroyedByEffects, src)
                        || (theirs && (ctx.has_flag(o, z, inst, FlagMeaning::CannotBeDestroyedByOpponentEffects) || ctx.has_flag(o, z, inst, FlagMeaning::CannotLeaveByOpponentEffects)));
                    let field = z == roles.board || Some(z) == roles.support_zone;
                    let h = inst.handle;
                    drop(ctx);
                    if field && !protected {
                        crate::cov::hit("remove-that-card");
                        self.try_destroy(o, h, false);
                    }
                }
            }
            Block::MoveThat { to, top, from: Some(fz), face_up, .. } => {
                self.finish_action();
                // only while the remembered card still lies in that zone of the controller (a card that moved is a new card)
                if let Some((o, z, i)) = t.chosen.and_then(|h| self.locate(h)).filter(|&(o, z, _)| o == t.player && z == *fz) {
                    crate::cov::hit("move-that-card-from-zone");
                    let c = self.take_from(o, z, i);
                    let h = c.handle;
                    let went = self.put_moved(o, z, *to, c, *top);
                    if *face_up {
                        if let Some(c) = self.players[o].zones[went].iter_mut().find(|c| c.handle == h) {
                            c.face_up = true;
                        }
                    }
                }
            }
            Block::MoveThat { to, top, library_only, .. } => {
                self.finish_action();
                if let Some((o, z, i)) = t.chosen.and_then(|h| self.locate(h)) {
                    let h = self.players[o].zones[z][i].handle;
                    // only while it still lies in its owner's library, where it was revealed (a card that moved is a new card,
                    // rule 3-1-6; a drawn one is in the hand and stays there)
                    if o == t.player && z == roles.library {
                        crate::cov::hit("move-that-card");
                        if z == *to {
                            // within the zone (the revealed top card of the deck to its bottom): face down again, and its owner
                            // knows where it is
                            self.forget_effect_reveal(h);
                            if (*top && i > 0) || (!*top && i + 1 != self.players[o].zones[z].len()) {
                                self.set_setup_deck_changed(o, z, true);
                            }
                            let mut c = self.players[o].zones[z].remove(i);
                            c.face_up = false;
                            if *top {
                                self.players[o].zones[z].insert(0, c);
                            } else {
                                self.players[o].zones[z].push(c);
                                if z == roles.library {
                                    self.players[o].known_bottom.push(h);
                                }
                            }
                            self.refresh_known(o);
                        } else {
                            self.move_card(o, z, i, h, *to, *top);
                        }
                    } else if !*library_only && self.ctx().is_unit_zone(z) && Some(z) != roles.primary_unit && !self.ctx().is_unit_zone(*to) {
                        // a card on the field (a Character an earlier step played or chose) leaves it for its owner's zone `to`,
                        // as a move by effect (a Leader stays, rule 3-6-3; the opponent's protection holds, 1-3-3)
                        let protected = o != t.player && self.ctx().has_flag(o, z, &self.players[o].zones[z][i], FlagMeaning::CannotLeaveByOpponentEffects);
                        if !protected {
                            crate::cov::hit("move-that-card-from-field");
                            if !self.ask_replacement(o, h, Leaving::Move { to: *to, top: *top, face_up: false, private: false, reveal: false }, 0) {
                                self.move_card(o, z, i, h, *to, *top);
                            }
                        }
                    }
                }
            }
            Block::Play { src: PlaySource::SelfCard, cost, on_play, rested, .. } => {
                self.finish_action();
                let ok = self.locate(t.source).is_some_and(|(o, z, i)| o == t.player && !self.ctx().is_unit_zone(z) && self.ctx().may_play(o, z, &self.players[o].zones[z][i], Some(*cost)));
                if ok && self.ctx().play_affordable(t.player, *cost) {
                    crate::cov::hit("play-self");
                    if let (PlayCost::Pay(n), Some(pay)) = (cost, self.play_pay()) {
                        self.pay(t.player, pay, *n);
                    }
                    self.begin_enter(t.player, t.source, None, *on_play, *rested);
                }
            }
            Block::Invoke { main: None } => {
                self.finish_action();
                if let Some(card) = t.chosen {
                    self.invoke_effect(t.player, card, Trigger::OnTaken);
                }
            }
            Block::Invoke { main: Some(_) } => unreachable!("a chosen invocation is a selecting block"),
            Block::Play { src: PlaySource::ThatCard, cost, on_play, rested, .. } => {
                // "you may play that card": the remembered card, from a zone of the controller that is not a unit zone (a revealed
                // top card of the deck), if it may be played (rules 3-7-3, 4-7)
                self.finish_action();
                let ok = t.chosen.and_then(|h| self.locate(h)).is_some_and(|(o, z, i)| {
                    let inst = &self.players[o].zones[z][i];
                    let def = &game.cards[inst.def];
                    o == t.player && !self.ctx().is_unit_zone(z) && self.ctx().is_unit_zone(game.ruleset.kinds[def.kind].play_to) && def.needs.is_empty() && !def.is_response_only() && self.ctx().may_play(o, z, inst, Some(*cost)) && !self.ctx().no_play_by_effect(inst)
                });
                if let (true, Some(h)) = (ok && self.ctx().play_affordable(t.player, *cost), t.chosen) {
                    crate::cov::hit("play-that-card");
                    if let (PlayCost::Pay(n), Some(pay)) = (cost, self.play_pay()) {
                        self.pay(t.player, pay, *n);
                    }
                    self.begin_enter(t.player, h, None, *on_play, *rested);
                }
            }
            Block::Play { src: PlaySource::Picked, on_play, rested, .. } => {
                // "Play 1 card and play the other card rested": the cards the `select` blocks kept
                let cards = picked_play_options(&self.ctx(), t.player);
                match cards.len() {
                    0 => {
                        self.picked.clear();
                        self.finish_action();
                    }
                    1 => {
                        crate::cov::hit("play-picked-one");
                        self.picked.clear();
                        self.finish_action();
                        if let Opt::Card(h) = cards[0] {
                            self.begin_enter(t.player, h, None, *on_play, false);
                        }
                    }
                    _ => {
                        crate::cov::hit("play-picked-asked");
                        // the cards are open (a public zone): the question shows nothing hidden
                        self.offer(Prompt { player: t.player, purpose: Purpose::PlayFirst, options: cards, auto: false });
                    }
                }
                let _ = rested;
            }
            Block::Play { src: PlaySource::Chosen(_), .. } => unreachable!("a chosen play is a selecting block"),
            Block::ReturnResources { count, from } => {
                crate::cov::hit("return-resources");
                match from {
                    ReturnFrom::Attached => self.return_to_resources(t.source, *count),
                    ReturnFrom::Pool => {
                        if let (Some(rz), Some(ActionDef::Attach { pool, .. })) = (roles.resource_deck, game.ruleset.attach.map(|i| &game.ruleset.actions[i])) {
                            let (mut n, mut first) = (0, None);
                            for _ in 0..*count {
                                if self.players[t.player].zones[*pool].is_empty() {
                                    break;
                                }
                                let mut c = self.take_from(t.player, *pool, 0);
                                c.rested = false;
                                first.get_or_insert((c.handle, c.def));
                                n += 1;
                                self.put_in(t.player, rz, c);
                            }
                            self.resources_returned(t.player, n, first);
                        }
                    }
                }
                self.finish_action();
            }
            Block::ReturnChosen { count, who, down_to, active_only } => {
                let Some(p) = self.who_players(*who, t.player).first().copied() else {
                    self.finish_action();
                    return;
                };
                let options = return_options(&self.ctx(), p, *active_only);
                let done = match down_to {
                    Some(a) => {
                        crate::cov::hit("return-down-to");
                        resources_on_field(&self.ctx(), p) as i64 <= self.effect_amount(&t, a)
                    }
                    None => t.sub >= *count,
                };
                if done || options.is_empty() {
                    // one event for all the cards returned (`on-resources-returned` counts them; they lie on top of the deck's end)
                    let n = if down_to.is_some() { t.sub } else { t.sub.min(*count) };
                    if let Some(rz) = roles.resource_deck {
                        let first = self.players[p].zones[rz].last().map(|c| (c.handle, c.def));
                        self.finish_action();
                        self.resources_returned(p, n, first);
                    } else {
                        self.finish_action();
                    }
                    return;
                }
                crate::cov::hit("return-chosen-asked");
                // the cards are public; equal choices are offered once (rule 8-3-1-6: the player selects which)
                self.offer(Prompt { player: p, purpose: Purpose::ReturnResource, options, auto: true });
            }
            Block::MoveGiven { .. } => match move_given_options(&self.ctx(), &t, block) {
                None => self.finish_action(),
                Some(options) => {
                    crate::cov::hit(if t.sub == 0 { "move-given-target" } else { "move-given-card" });
                    // public cards: a lone unit is taken without a question
                    self.offer(Prompt { player: t.player, purpose: Purpose::MoveGiven, options, auto: t.sub == 0 });
                }
            },
            Block::SetResources { rested, count, who, .. } => {
                crate::cov::hit(if *rested { "rest-resources" } else { "ready-resources" });
                for p in self.who_players(*who, t.player) {
                    self.set_resources(&t, p, *rested, *count);
                }
                self.finish_action();
            }
            Block::Give { .. } => unreachable!("a selecting block"),
            Block::SetRestSelf { rested } => {
                crate::cov::hit(if *rested { "block-rest-self" } else { "block-ready-self" });
                if let Some((o, z, i)) = self.locate(t.source) {
                    if o == t.player && self.ctx().is_unit_zone(z) && !(*rested && self.ctx().cannot_rest(o, z, &self.players[o].zones[z][i], false)) {
                        if *rested {
                            self.set_rested(o, z, i);
                        } else {
                            self.players[o].zones[z][i].rested = false;
                        }
                    }
                }
                self.finish_action();
            }
            Block::PlayerRule { rule, who, duration } => {
                crate::cov::hit("block-player-rule");
                // a rule for the battle needs a battle in progress (as a battle-long bonus does)
                let battle = *duration == BonusDuration::EndOfBattle;
                if battle && !self.stack.iter().any(|x| matches!(x, Task::Battle { .. })) {
                    self.finish_action();
                    return;
                }
                for p in self.who_players(*who, t.player) {
                    let until = self.expiry_turn(*duration, t.player, p);
                    let eligible = if let PlayerRule::Replace { snapshot: true, filter, .. } = rule {
                        let ctx = self.ctx();
                        let mut handles = Vec::new();
                        for (zone, cards) in self.players[p].zones.iter().enumerate().filter(|(zone, _)| replacement_snapshot_zone(&game.ruleset, *zone)) {
                            handles.extend(cards.iter().filter(|card| filter.kind_ok(game.cards[card.def].kind) && ctx.matches_with_any_zone(p, zone, card, filter)).map(|card| card.handle));
                        }
                        handles.sort_unstable_by_key(|handle| handle.0);
                        Some(handles)
                    } else {
                        None
                    };
                    let origin = self.expiry_origin(until, *duration);
                    self.players[p].rules.push(RuleRef { def: t.def, effect: t.effect, action: t.action, controller: t.player, until, eligible, origin });
                }
                self.finish_action();
            }
            Block::Remove { .. } | Block::Move { .. } | Block::SetRest { .. } | Block::Reveal { .. } | Block::TurnFace { .. } | Block::Select { .. } => unreachable!("a selecting block"),
        }
    }

    /// Shuffle a zone of `p` with the game's generator (a shuffled library forgets its known bottom).
    fn shuffle_zone(&mut self, p: usize, zone: usize) {
        self.set_setup_deck_changed(p, zone, false);
        let mut cards = std::mem::take(&mut self.players[p].zones[zone]);
        if let Some(shuffled) = &mut self.shuffled {
            shuffled.extend(cards.iter().map(|card| card.handle));
        }
        if let Some(audit) = &mut self.audit { audit.shuffle = true; }
        self.rng.shuffle(&mut cards);
        for card in &mut cards {
            self.forget_effect_reveal(card.handle);
            card.face_up = false;
        }
        self.players[p].zones[zone] = cards;
        if zone == self.game.0.ruleset.roles.library {
            self.players[p].known_bottom.clear();
            self.players[p].known_top.clear();
        }
    }

    /// Move up to `n` top cards of `from` to the top of `p`'s damage zone (face up if asked), one at a time.
    fn add_to_damage(&mut self, p: usize, from: usize, n: u32, face_up: bool) {
        let Some(dz) = self.game.0.ruleset.damage_zone else { return };
        for _ in 0..n {
            if self.players[p].zones[from].is_empty() {
                break;
            }
            let c = self.take_from(p, from, 0);
            let h = c.handle;
            let went = self.put_at(p, dz, c, true);
            if went == dz && face_up {
                self.players[p].zones[dz][0].face_up = true;
            }
            debug_assert!(self.players[p].zones[went].iter().any(|x| x.handle == h));
        }
    }

    /// Move up to `n` cards of `p`'s resource deck to the attach pool, tired with `rested` (rule 3-9-3: active unless the effect
    /// says otherwise). The resource deck is an open zone of interchangeable cards, so its first cards go.
    /// Tire (`rested`) or ready up to `count` cards of the attach pool of player `p`, in the order they lie (the cards of a pool are
    /// interchangeable). A player rule against readying keeps the cards of the effect's own controller as they are.
    fn set_resources(&mut self, t: &EffectTask, p: usize, rested: bool, count: u32) {
        let game = self.game.0.clone();
        let Some(ActionDef::Attach { pool, .. }) = game.ruleset.attach.map(|i| &game.ruleset.actions[i]) else { return };
        if !rested && p == t.player && self.ctx().no_ready_resources(p, game.cards[t.def].kind) {
            crate::cov::hit("player-rule-no-ready-resources");
            return;
        }
        let candidates: Vec<Handle> = self.players[p].zones[*pool].iter().filter(|c| c.rested != rested).map(|c| c.handle).collect();
        let mut left = count;
        for c in self.players[p].zones[*pool].iter_mut() {
            if left == 0 {
                break;
            }
            if c.rested != rested {
                c.rested = rested;
                left -= 1;
            }
        }
        let taken = candidates.iter().take(count as usize).copied().collect();
        self.note_resource_pick(t.player, p, if rested { PickKind::Rest } else { PickKind::Ready }, candidates, taken);
    }

    fn add_resources(&mut self, p: usize, n: u32, rested: bool) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let (Some(rz), Some(ActionDef::Attach { pool, .. })) = (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) else { return };
        let pool = *pool;
        crate::cov::hit(if rested { "add-resources-rested" } else { "add-resources-active" });
        for _ in 0..n {
            if self.players[p].zones[rz].is_empty() {
                break;
            }
            let at = self.resource_take_index(p, rz);
            let c = self.take_from(p, rz, at);
            let h = c.handle;
            let went = self.put_at(p, pool, c, false);
            if let Some(c) = self.players[p].zones[went].iter_mut().find(|c| c.handle == h) {
                c.rested = rested && rs.zones[went].restable;
            }
        }
    }

    /// Move up to `n` top cards of `p`'s library to the trash, one at a time (rule 3-2-3); fewer if the library runs out.
    fn mill(&mut self, p: usize, n: u32) {
        let roles = self.game.0.ruleset.roles;
        crate::cov::hit("block-mill");
        for _ in 0..n {
            if self.players[p].zones[roles.library].is_empty() {
                break;
            }
            let c = self.take_from(p, roles.library, 0);
            self.put_in(p, roles.trash, c);
        }
    }

    /// The taking part of a look-top block is over and `m` cards looked at are still on top of the library: place them as the
    /// block says (rule 3-1-7: in the order the owner chooses; 3-5-2: the trash's order is the owner's to change at will).
    fn look_rest(&mut self, m: usize) {
        let game = self.game.0.clone();
        let t = *self.top_effect();
        let Block::LookTop { order_rest, rest, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] else { unreachable!("not a look-top block") };
        let (p, lib) = (t.player, game.ruleset.roles.library);
        let m = m.min(self.players[p].zones[lib].len());
        match rest {
            LookRest::Bottom if *order_rest && m >= 2 => {
                let top = self.top_effect();
                top.sub = m as u32;
            }
            LookRest::Bottom => {
                self.look_to_bottom(p, m);
                self.look_done();
            }
            LookRest::Trash => {
                crate::cov::hit("look-rest-trash");
                for _ in 0..m {
                    let c = self.take_from(p, lib, 0);
                    self.put_in(p, game.ruleset.roles.trash, c);
                }
                self.look_done();
            }
            LookRest::Top | LookRest::TopOrBottom => {
                if m >= 2 {
                    self.top_effect().sub = LOOK_ARRANGE | ((m as u32) << 12) | m as u32;
                } else {
                    self.look_arranged(m);
                }
            }
        }
    }

    fn finish_look_selection(&mut self, task: EffectTask, block: &Block) {
        let Block::LookTop { play, .. } = block else { unreachable!() };
        let library = self.game.0.ruleset.roles.library;
        let cards = std::mem::take(&mut self.picked);
        let remaining = look_remaining(&self.ctx(), task.player, block, task.number, cards.len() as u32);
        if *play {
            if !cards.is_empty() {
                crate::cov::hit("look-play");
                crate::cov::hit("look-play-several");
            }
            for (offset, handle) in cards.iter().enumerate() {
                let deck = &mut self.players[task.player].zones[library];
                let index = deck.iter().position(|card| card.handle == *handle).expect("selected library card");
                let card = deck.remove(index);
                deck.insert(remaining + cards.len() - 1 - offset, card);
            }
            self.refresh_known(task.player);
            self.top_effect().number = Some(cards.len() as i64);
        } else {
            for handle in cards {
                self.move_look_take(task.player, handle, block);
            }
        }
        self.look_rest(remaining);
    }

    fn move_look_take(&mut self, player: usize, handle: Handle, block: &Block) {
        let Block::LookTop { to, top, reveal_taken, face_up, private_take, .. } = block else { unreachable!() };
        let game = self.game.0.clone();
        let lib = game.ruleset.roles.library;
        let index = self.players[player].zones[lib].iter().position(|card| card.handle == handle).expect("selected library card");
        let card = self.take_from(player, lib, index);
        if *face_up {
            crate::cov::hit("look-to-life-face-up");
            let went = self.put_at(player, *to, card, true);
            if let Some(inst) = self.players[player].zones[went].iter_mut().find(|inst| inst.handle == handle) {
                inst.face_up = true;
            }
        } else if *private_take {
            self.put_at(player, *to, card, *top);
        } else {
            if *reveal_taken && !(game.ruleset.scoped_reveals && game.ruleset.reveal_secret_moves
                && game.ruleset.zones[lib].visibility != Visibility::Public && game.ruleset.zones[*to].visibility != Visibility::Public)
            {
                self.mark_turn(player, MarkKind::Revealed, card.def, None, player);
            }
            self.put_moved(player, lib, *to, card, *top);
        }
    }

    /// The `m` cards looked at are in their chosen order on top of the library: done for `top`, the top-or-bottom question for
    /// `top-or-bottom`.
    fn look_arranged(&mut self, m: usize) {
        let game = self.game.0.clone();
        let t = *self.top_effect();
        let Block::LookTop { rest, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] else { unreachable!("not a look-top block") };
        if *rest == LookRest::TopOrBottom && m > 0 {
            self.top_effect().sub = LOOK_END | m as u32;
        } else {
            self.look_done();
        }
    }

    /// Move the top `m` cards of `p`'s library to its bottom in their order; the player has seen them and knows where they are.
    fn look_to_bottom(&mut self, p: usize, m: usize) {
        let lib = self.game.0.ruleset.roles.library;
        if m > 0 && m < self.players[p].zones[lib].len() {
            self.set_setup_deck_changed(p, lib, true);
        }
        let zone = &mut self.players[p].zones[lib];
        let m = m.min(zone.len());
        let mut rest: Vec<CardInst> = zone.drain(0..m).collect();
        rest.iter_mut().for_each(|c| c.face_up = false);
        let known: Vec<Handle> = rest.iter().map(|c| c.handle).collect();
        zone.extend(rest);
        for &handle in &known {
            self.forget_effect_reveal(handle);
        }
        self.refresh_known(p);
        self.players[p].known_bottom.extend(known);
        self.refresh_known(p);
    }

    /// A look-top block is finished; with `play` the card taken to be played enters now (free).
    fn look_done(&mut self) {
        let game = self.game.0.clone();
        let t = *self.top_effect();
        let Block::LookTop { play, rested, take, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] else { unreachable!("not a look-top block") };
        self.finish_action();
        if !*play {
            return;
        }
        if *take > 1 {
            // The cards taken to play lie at the top of the library now (the rest went to the bottom or the trash), the one taken last
            // on top. They enter one after the other, the one taken first first (a full board asks which unit to send away each time).
            let lib = game.ruleset.roles.library;
            let n = t.number.unwrap_or(0).clamp(0, 8) as usize;
            let cards: Vec<Handle> = self.players[t.player].zones[lib].iter().take(n).map(|c| c.handle).collect();
            let grouped = deferred_look(&game.ruleset, &game.cards[t.def].effects[t.effect].actions[t.action]);
            if grouped && !cards.is_empty() {
                self.ensure_entry_batch(false);
            }
            for h in cards {
                if grouped {
                    let (_, _, index) = self.locate(h).expect("selected library card");
                    self.players[t.player].zones[lib][index].face_up = true;
                }
                self.stack.push(Task::Enter { player: t.player, card: h, action: None, fire_play: true, rested: *rested, grouped });
            }
            return;
        }
        if let Some(h) = t.chosen {
            if self.locate(h).is_some_and(|(o, z, _)| o == t.player && z == game.ruleset.roles.library) {
                self.begin_enter(t.player, h, None, true, *rested);
            }
        }
    }

    fn resolve_prompt(&mut self, prompt: Prompt, index: usize) {
        let game = self.game.0.clone();
        let roles = game.ruleset.roles;
        let opt = prompt.options[index];
        if let (Purpose::ResourcePick, Opt::Card(h)) = (prompt.purpose, opt) {
            self.answer_resource_pick(h);
            return;
        }
        if self.answer_payment(prompt.purpose, opt) {
            return;
        }
        match (prompt.purpose, opt) {
            (Purpose::PayCost, Opt::Yes) => {
                let t = *self.top_effect();
                let eff = &game.cards[t.def].effects[t.effect];
                let mut stage = 2;
                if let Some(cost) = &eff.cost {
                    if !self.can_pay_cost(t.player, cost, Some(t.source)) {
                        // Said yes to a cost that cannot be paid: nothing happens.
                        crate::cov::hit("cost-unpayable-yes");
                        self.stack.pop();
                        return;
                    }
                    if eff.trigger != Trigger::Activate {
                        // used once the cost is agreed to (rule 10-2-13-5), before a cost part can move the card away
                        self.mark_used(t.source, t.def, t.effect);
                    }
                    self.pay_cost(t.player, cost, t.source);
                    if !cost.question_parts().is_empty() {
                        stage = 3;
                    }
                } else if eff.trigger != Trigger::Activate {
                    self.mark_used(t.source, t.def, t.effect);
                }
                self.top_effect().stage = stage;
            }
            (Purpose::PayCost, _) => {
                crate::cov::hit("cost-declined");
                self.stack.pop();
            }
            (Purpose::MoveGiven, Opt::Card(h)) => {
                let t = *self.top_effect();
                let p = prompt.player;
                if t.sub == 0 {
                    let top = self.top_effect();
                    top.chosen = Some(h);
                    top.sub = 1;
                } else {
                    if let (Some(target), Some(c)) = (t.chosen, self.take_attached(p, h)) {
                        if let Some((o, z, i)) = self.locate(target) {
                            self.players[o].zones[z][i].attached.push(c);
                            self.given(o, target);
                        }
                    }
                    self.top_effect().sub += 1;
                }
            }
            (Purpose::MoveGiven, _) => self.finish_action(),
            (Purpose::Discard, Opt::Card(h)) => {
                let i = self.players[prompt.player].zones[roles.hand].iter().position(|c| c.handle == h).expect("discard option is in hand");
                let c = self.take_from(prompt.player, roles.hand, i);
                let d = c.def;
                self.put_in(prompt.player, roles.trash, c);
                self.top_effect().sub += 1;
                self.hand_trashed(prompt.player, h, d);
            }
            (Purpose::Target, Opt::Card(handle)) => {
                let t = *self.top_effect();
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                self.finish_action();
                self.top_effect().chosen = Some(handle);
                self.apply_selected(block, handle, t.player, t.source);
            }
            (Purpose::Pick, Opt::Card(handle)) => {
                crate::cov::hit("pick-taken");
                let t = *self.top_effect();
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                if t.sub & GIVE_PICK != 0 && matches!(block, Block::Give { up_to: true, .. }) {
                    let left = ((t.sub & GIVE_TOTAL) >> 6).saturating_sub(1);
                    self.top_effect().sub = (t.sub & 63) | if left > 0 { GIVE_PICK | (left << 6) } else { 0 };
                    if let Some(unit) = t.chosen {
                        self.give_pool_card(unit, handle);
                    }
                    return;
                }
                if give_from_pool_choice(block, false) && t.sub == 1 {
                    if let Some(unit) = t.chosen {
                        self.give_pool_card(unit, handle);
                    }
                    self.picked.clear();
                    self.finish_action();
                    return;
                }
                self.top_effect().sub += 1;
                self.top_effect().chosen = Some(handle);
                let batched_remove = self.batch_removal(block, t.sub).is_some();
                let deferred = block.active_selector(t.sub).is_some_and(|sel| deferred_pick(&game.ruleset, block, sel));
                if deferred || batched_remove || matches!(block, Block::Bonus { .. } | Block::Give { .. } | Block::SetRest { .. } | Block::Select { keep: true, .. } | Block::SetBase { copy: Some(CopyFrom::EachOther), .. } | Block::Play { together: true, .. } | Block::Move { order: true, private: true, .. }) || block.active_selector(t.sub).and_then(|s| s.pick).is_some_and(|k| k.count || k.distinct || k.distinct_kinds) {
                    self.picked.push(handle);
                }
                if let Some((stat, _)) = block.active_selector(t.sub).and_then(|s| s.pick).and_then(|k| k.total) {
                    // the running total, read before the block acts on the card (a K.O. moves it away)
                    if let Some((o, z, i)) = self.locate(handle) {
                        let v = self.ctx().stat(o, z, &self.players[o].zones[z][i], stat);
                        let top = self.top_effect();
                        top.number = Some(top.number.unwrap_or(0).saturating_add(v));
                    }
                }
                if matches!(block, Block::Invoke { .. }) {
                    self.finish_action();
                }
                if deferred {
                    return;
                }
                if matches!(block, Block::Give { up_to: true, .. }) {
                    self.top_effect().sub |= GIVE_AMOUNT;
                } else if !batched_remove && !give_from_pool_choice(block, false) && !matches!(block, Block::Play { together: true, .. } | Block::Move { order: true, private: true, .. }) {
                    self.apply_selected(block, handle, t.player, t.source);
                }
            }
            (Purpose::Pick, _) => {
                crate::cov::hit("pick-stopped");
                let t = *self.top_effect();
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                if let Some(sel) = block.active_selector(t.sub) {
                    if sel.filter.that_card.is_some() && pick_count(block, t.sub) == 0 {
                        self.top_effect().chosen = None;
                    }
                    self.count_picks(sel);
                }
                self.end_selection(block, t.sub)
            }
            (Purpose::Replace, Opt::Card(h)) => {
                crate::cov::hit("replace-on-play");
                if let Some(Task::Enter { player, card, action, fire_play, rested, grouped }) = self.stack.pop() {
                    if let Some(rz) = game.ruleset.replace_on_play {
                        self.send_away(player, h, rz);
                    }
                    self.finish_enter(player, card, action, fire_play, rested, grouped);
                }
            }
            (Purpose::CostDiscard, Opt::Card(h)) if matches!(self.stack.last(), Some(Task::AttackCost { .. })) => {
                crate::cov::hit("attack-cost-discard");
                let p = prompt.player;
                if let Some(i) = self.players[p].zones[roles.hand].iter().position(|c| c.handle == h) {
                    let c = self.take_from(p, roles.hand, i);
                    let d = c.def;
                    self.put_in(p, roles.trash, c);
                    self.hand_trashed(p, h, d);
                }
                let Some(Task::AttackCost { action, attacker, target, left, .. }) = self.stack.last_mut().map(|t| t.clone()) else { unreachable!("checked above") };
                if left > 1 {
                    if let Some(Task::AttackCost { left, .. }) = self.stack.last_mut() {
                        *left -= 1;
                    }
                } else {
                    // paid: the attack is declared now, if its unit (and its target) are still there and the unit is still active
                    self.stack.pop();
                    let ok = self.locate(attacker).is_some_and(|(o, z, i)| o == self.active && !self.players[o].zones[z][i].rested)
                        && match target {
                            TargetRef::Player(seat) => self.alive[seat],
                            TargetRef::Unit(h) => self.locate(h).is_some(),
                        };
                    if ok {
                        let t = match target {
                            TargetRef::Player(seat) => AttackTarget::Player { seat },
                            TargetRef::Unit(card) => AttackTarget::Unit { card },
                        };
                        self.do_attack(action, attacker, t);
                    }
                }
            }
            (Purpose::PlaceEnd, o) => {
                // the cards looked at (already in the chosen order on top of the library) stay on top, or all go to the bottom
                let t = *self.top_effect();
                let LookPhase::End(m) = look_phase(t.sub) else { unreachable!("a look-top top-or-bottom question is asked at its end phase") };
                if o == Opt::No {
                    crate::cov::hit("look-rest-bottom");
                    self.look_to_bottom(prompt.player, m);
                } else {
                    crate::cov::hit("look-rest-top");
                }
                self.look_done();
            }
            (Purpose::TopOrder, Opt::Card(h)) if matches!(self.stack.last(), Some(Task::Effect(e))
                if e.stage == 2 && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Move { order: true, top: true, .. }))) =>
            {
                let t = *self.top_effect();
                let mine = prompt.player == t.player;
                let (count, left) = if mine { (t.sub & 0xFF, (t.sub >> 16) & 0x3F) } else { ((t.sub >> 8) & 0xFF, (t.sub >> 22) & 0x3F) };
                let player = &mut self.players[prompt.player];
                let library = &mut player.zones[roles.library];
                let index = library[..count as usize].iter().position(|c| c.handle == h).expect("a pending top card");
                let card = library.remove(index);
                library.insert((count - left) as usize, card);
                player.known_top = library.iter().take(player.known_top.len()).map(|c| c.handle).collect();
                self.top_effect().sub = order_placed(t.sub, mine);
            }
            (Purpose::TopOrder, Opt::Card(h)) => {
                crate::cov::hit("look-arrange");
                let t = *self.top_effect();
                let LookPhase::Arrange(m, left) = look_phase(t.sub) else { unreachable!("an arranging question belongs to a look-top arrange phase") };
                let lib = &mut self.players[prompt.player].zones[roles.library];
                let start = m - left;
                let i = lib[start..m].iter().position(|c| c.handle == h).expect("the card is among those still to arrange") + start;
                let c = lib.remove(i);
                lib.insert(start, c);
                if start != i {
                    self.set_setup_deck_changed(prompt.player, roles.library, true);
                }
                self.refresh_known(prompt.player);
                if left <= 2 {
                    self.look_arranged(m);
                } else {
                    self.top_effect().sub = LOOK_ARRANGE | ((m as u32) << 12) | (left as u32 - 1);
                }
            }
            (Purpose::BottomOrder, Opt::Card(h))
                if matches!(self.stack.last(), Some(Task::Effect(e)) if e.stage == 2 && matches!(game.cards[e.def].effects[e.effect].actions.get(e.action), Some(Block::Move { order: true, .. }))) =>
            {
                crate::cov::hit("move-order");
                self.place_at_bottom(prompt.player, h);
                let t = *self.top_effect();
                self.top_effect().sub = order_placed(t.sub, prompt.player == t.player);
            }
            (Purpose::ArrangeHand, choice) => {
                if let Opt::Card(handle) = choice {
                    let at = self.top_effect().sub as usize;
                    let hand = &mut self.players[prompt.player].zones[roles.hand];
                    let from = hand[at..].iter().position(|card| card.handle == handle).expect("option identifies a remaining hand card") + at;
                    let card = hand.remove(from);
                    hand.insert(at, card);
                    self.top_effect().sub = if at + 2 < self.players[prompt.player].zones[roles.hand].len() { at as u32 + 1 } else { BLIND_SELECT };
                } else {
                    self.top_effect().sub = BLIND_SELECT;
                }
            }
            (Purpose::BlindHand, Opt::Mode(slot)) => {
                let task = *self.top_effect();
                let Block::BlindHand { count, opponent_owns, discard, .. } = game.cards[task.def].effects[task.effect].actions[task.action] else { unreachable!() };
                let owner = if opponent_owns { 1 - task.player } else { task.player };
                let hand = &self.players[owner].zones[roles.hand];
                let first = (task.sub & (BLIND_SELECT - 1)) as usize;
                if count == 2 && first == 0 && hand.len() > 1 {
                    self.top_effect().sub = BLIND_SELECT | (slot as u32 + 1);
                } else {
                    let mut indices = vec![slot];
                    if first > 0 {
                        indices.insert(0, first - 1);
                    }
                    self.top_effect().chosen = Some(self.players[owner].zones[roles.hand][slot].handle);
                    if discard {
                        let handles: Vec<_> = indices.iter().map(|&index| self.players[owner].zones[roles.hand][index].handle).collect();
                        for handle in handles {
                            let (_, _, index) = self.locate(handle).expect("blind options remain in the hand until the whole pick ends");
                            let card = self.take_from(owner, roles.hand, index);
                            let def = card.def;
                            self.put_in(owner, roles.trash, card);
                            self.hand_trashed(owner, handle, def);
                        }
                    } else {
                        for index in indices {
                            self.reveal_for_effect(owner, roles.hand, index);
                        }
                    }
                    self.finish_action();
                }
            }
            (Purpose::HowMany, Opt::Mode(k)) => {
                let t = *self.top_effect();
                let p = prompt.player;
                let k = k as u32;
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                match block {
                    Block::Draw { .. } => {
                        if k == 0 {
                            crate::cov::hit("draw-up-to-stopped");
                            self.finish_action();
                        } else {
                            self.top_effect().sub += 1;
                            self.draw_by_effect(p);
                        }
                    }
                    Block::AddToDamage { from, face_up, .. } => {
                        self.finish_action();
                        self.add_to_damage(p, *from, k, *face_up);
                    }
                    Block::AddResources { rested, .. } => {
                        self.finish_action();
                        self.add_resources(p, k, *rested);
                    }
                    Block::SetResources { rested, who, .. } => {
                        // the controller chose the number; the cards are those of the players the block names
                        self.finish_action();
                        crate::cov::hit(if *rested { "rest-resources-chosen" } else { "ready-resources-chosen" });
                        for q in self.who_players(*who, t.player) {
                            self.set_resources(&t, q, *rested, k);
                        }
                    }
                    Block::Mill { .. } => {
                        self.finish_action();
                        self.mill(p, k);
                    }
                    Block::Give { up_to: true, any_state, rested_only, .. } => {
                        if let Some(recipient) = t.chosen {
                            let total = (t.sub & GIVE_TOTAL) >> 6;
                            if t.sub & GIVE_SPLIT != 0 {
                                self.top_effect().sub = t.sub & 63;
                                self.give_selected(block, recipient, t.player, total, k as usize);
                            } else if *any_state && k != 0 {
                                self.top_effect().sub = t.sub | GIVE_SPLIT | (k << 6);
                            } else if *rested_only && k != 0 {
                                self.top_effect().sub = (t.sub & 63) | GIVE_PICK | (k << 6);
                            } else {
                                self.top_effect().sub = t.sub & 63;
                                self.give_selected(block, recipient, t.player, k, 0);
                            }
                        }
                    }
                    Block::Give { .. } => {
                        // the number of active DON!! cards among those given
                        crate::cov::hit("give-state-chosen");
                        let top = self.top_effect();
                        top.number = Some(k as i64);
                        top.sub = GIVE_ASKED;
                    }
                    Block::LookTop { .. } => {
                        // the number of cards looked at: the effect remembers it and the look goes on (nothing to look at for 0)
                        crate::cov::hit("look-up-to");
                        if k == 0 {
                            self.finish_action();
                        } else {
                            let top = self.top_effect();
                            top.number = Some(k as i64);
                            top.sub = LOOK_TAKEN;
                        }
                    }
                    Block::TakeBuffer { bottom, to, who, .. } => {
                        self.finish_action();
                        // the controller chose; the cards are the named player's
                        if let Some(&owner) = self.who_players(*who, t.player).first() {
                            for _ in 0..k {
                                self.take_buffer(owner, *bottom, *to);
                            }
                        }
                    }
                    _ => unreachable!("a how-many question belongs to a block with `up_to`"),
                }
            }
            (Purpose::PlayFirst, Opt::Card(h)) => {
                // the chosen card enters normally, the other one rested (each may ask which unit to send away when the board is full)
                let t = *self.top_effect();
                let Block::Play { on_play, rested, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] else { unreachable!("a play-first question belongs to a play block") };
                let cards: Vec<Handle> = picked_play_options(&self.ctx(), t.player).into_iter().filter_map(|o| if let Opt::Card(c) = o { (c != h).then_some(c) } else { None }).collect();
                self.picked.clear();
                self.finish_action();
                self.ensure_entry_batch(false);
                // pushed in reverse so the chosen card enters first
                for c in std::iter::once(h).chain(cards).rev() {
                    self.stack.push(Task::Enter { player: t.player, card: c, action: None, fire_play: *on_play, rested: *rested && c != h, grouped: true });
                }
            }
            (Purpose::ReturnResource, Opt::Card(h)) => {
                crate::cov::hit("return-chosen");
                let p = prompt.player;
                self.return_one_resource(p, h);
                self.top_effect().sub += 1;
            }
            (Purpose::ReturnResource, _) => {
                self.finish_action();
            }
            // the cards were shown; any answer goes on (they stay where they are, 11-3-3)
            (Purpose::Peek, _) => self.finish_action(),
            (Purpose::ChooseNumber, Opt::Mode(k)) => {
                let t = *self.top_effect();
                if let Block::ChooseNumber { .. } = &game.cards[t.def].effects[t.effect].actions[t.action] {
                    let top = self.top_effect();
                    top.number = Some(k as i64);
                    top.action += 1;
                    top.sub = 0;
                }
            }
            (Purpose::May, o) => {
                let t = *self.top_effect();
                if o == Opt::Yes {
                    crate::cov::hit("may-yes");
                    self.finish_action();
                } else if let Block::May { end, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] {
                    crate::cov::hit("may-no");
                    let top = self.top_effect();
                    top.action = *end;
                    top.sub = 0;
                }
            }
            (Purpose::ChooseOne, Opt::Mode(k)) => {
                let t = *self.top_effect();
                if let Block::Choose { modes, .. } = &game.cards[t.def].effects[t.effect].actions[t.action] {
                    let top = self.top_effect();
                    top.action = modes[k];
                    top.sub = 0;
                }
            }
            (Purpose::Respond, o) => self.resolve_response(prompt.player, o),
            (Purpose::FirstPlayer, Opt::Seat(s)) => {
                self.active = s;
                // the player who chose (until the end of setup `first_seat` names them; then it is the first player, rule 5-2-1-5-1)
                self.first_seat = prompt.player;
                if let Some(Task::Setup { step, .. }) = self.stack.first().cloned() {
                    self.set_setup(step + 1, 0);
                }
            }
            (Purpose::Mulligan, o) => {
                let Some(Task::Setup { step, pos }) = self.stack.first().cloned() else { return };
                if o == Opt::Yes {
                    self.mulligan(prompt.player);
                }
                self.set_setup(step, pos + 1);
            }
            (Purpose::Taken, o) => {
                if let Some(Task::Taken { player, source, def }) = self.stack.pop() {
                    if o != Opt::Yes || !game.cards[def].effects.iter().any(|effect| effect.trigger == Trigger::OnTaken) {
                        self.finish_damage_check(player, source);
                        return;
                    }
                    if o == Opt::Yes {
                        let has_effect = game.cards[def].effects.iter().any(|e| e.trigger == Trigger::OnTaken);
                        // Using the effect reveals the card in the declared public zone.
                        let damage = self.damage_rule();
                        let reveal = damage.and_then(|rule| rule.reveal_to);
                        let finishes = damage.is_some_and(|rule| rule.finish_to.is_some());
                        let mut from = None;
                        if let (true, Some(rz)) = (has_effect, reveal) {
                            if let Some((o, z, i)) = self.locate(source) {
                                if o == player {
                                    let inst = self.take_from(o, z, i);
                                    self.put_in(o, rz, inst);
                                    from = Some((z, i));
                                }
                            }
                        }
                        // An effect with an activation cost (the loader allows one only as the card's single `on-taken` effect, and
                        // only when using it reveals the card): its conditions must hold and the cost must be payable once the card
                        // has left staging (rules 8-4-1-1, 8-3-1-3). Otherwise the effect cannot be activated and the card goes to
                        // the ordinary destination unrevealed (10-1-5-2), exactly as after "no", so nothing hidden is learned. Paying is part of
                        // saying yes, like starting an activated ability.
                        if let Some((ei, e)) = game.cards[def].effects.iter().enumerate().find(|(_, e)| e.trigger == Trigger::OnTaken && e.cost.is_some()) {
                            if self.invoked_timing_negated(player, def, e) {
                                self.trigger_activated(player, source, def);
                                if finishes && from.is_some() {
                                    self.stack.push(Task::FinishTaken { player, source });
                                }
                                return;
                            }
                            let cost = e.cost.as_ref().expect("found with a cost");
                            let ok = e.conditions.iter().all(|c| self.cond_holds(player, source, c)) && self.can_pay_cost(player, cost, Some(source));
                            if !ok {
                                crate::cov::hit("trigger-cost-unpayable");
                                if let (Some((z, i)), Some(rz)) = (from, reveal) {
                                    if let Some(k) = self.players[player].zones[rz].iter().position(|c| c.handle == source) {
                                        let inst = self.players[player].zones[rz].remove(k);
                                        let i = i.min(self.players[player].zones[z].len());
                                        self.players[player].zones[z].insert(i, inst);
                                    }
                                }
                                self.finish_damage_check(player, source);
                                return;
                            }
                            crate::cov::hit("trigger-cost-paid");
                            self.trigger_activated(player, source, def);
                            if finishes && from.is_some() {
                                self.stack.push(Task::FinishTaken { player, source });
                            }
                            let stage = if cost.question_parts().is_empty() { 2 } else { 3 };
                            self.stack.push(Task::Effect(EffectTask { player, source, def, effect: ei, stage, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
                            self.pay_cost(player, cost, source);
                            return;
                        }
                        if has_effect {
                            if finishes && !game.cards[def].effects.iter().any(|effect| effect.trigger == Trigger::OnTaken
                                && (self.invoked_timing_negated(player, def, effect) || effect.conditions.iter().all(|condition| self.cond_holds(player, source, condition)))) {
                                if let (Some((zone, index)), Some(reveal_zone)) = (from, reveal) {
                                    if let Some(at) = self.players[player].zones[reveal_zone].iter().position(|card| card.handle == source) {
                                        let card = self.players[player].zones[reveal_zone].remove(at);
                                        self.players[player].zones[zone].insert(index, card);
                                    }
                                }
                                self.finish_damage_check(player, source);
                                return;
                            }
                            self.trigger_activated(player, source, def);
                            if finishes && from.is_some() {
                                self.stack.push(Task::FinishTaken { player, source });
                            }
                        }
                        // The card's `on-taken` effects run in the order the card lists them.
                        for (i, e) in game.cards[def].effects.iter().enumerate().rev() {
                            if e.trigger == Trigger::OnTaken {
                                self.stack.push(Task::Effect(EffectTask { player, source, def, effect: i, stage: 0, action: 0, sub: 0, chosen: None, number: None, expiry_group: None }));
                            }
                        }
                    }
                }
            }
            (Purpose::ReplaceInstead, o) => {
                if let Some(Task::Replace { player, target, leaving, tried, payment, order, .. }) = self.stack.pop() {
                    match o {
                        Opt::Card(h) => {
                            // Rules 8-1-3-4, 8-1-3-4-7: the replacing action is the owner's; the card does not leave.
                            if let Some((rdef, reff, source)) = order.as_ref().and_then(|progress| progress.selected).or_else(|| self.replacement_offer(player, target, leaving, tried)) {
                                if let Some(e) = reff {
                                    if game.cards[rdef].effects[e].once.is_some() {
                                        self.mark_used(source, rdef, e);
                                    }
                                }
                            }
                            crate::cov::hit("replacement-applied");
                            if let Some((o, z, i)) = self.locate(h) {
                                if o == player && z == game.ruleset.roles.hand {
                                    let c = self.take_from(o, z, i);
                                    self.put_in(o, game.ruleset.roles.trash, c);
                                }
                            }
                            if payment {
                                self.fail_cost();
                            }
                            self.finish_group_protection(true);
                        }
                        _ => self.continue_replacement(player, target, leaving, tried, payment, order),
                    }
                }
            }
            (Purpose::ReplaceMay, o) => {
                if let Some(Task::Replace { player, target, leaving, tried, payment, order, .. }) = self.stack.pop() {
                    let rep = order.as_ref().and_then(|progress| progress.selected).or_else(|| self.replacement_offer(player, target, leaving, tried));
                    let mut applied = false;
                    if let (Opt::Yes, Some((def, Some(e), src))) = (o, rep) {
                        let eff = &game.cards[def].effects[e];
                        // 8-1-3-4-5: a replacing action that cannot be carried out is not applied (a hidden cost found unpayable)
                        if self.replacement_actions_possible(player, src, eff) && eff.cost.as_ref().is_none_or(|c| self.can_pay_cost(player, c, Some(src))) {
                            applied = true;
                            crate::cov::hit("replacement-effect-applied");
                            // 8-1-3-4-7: the replacing action is an effect of the replacement's owner, carried out now (before the
                            // rest of what was going on, 8-1-3-4-4-1); "that card" is the card that stays
                            let stage = if eff.cost.as_ref().is_some_and(|c| !c.question_parts().is_empty()) { 3 } else { 2 };
                            if stage == 2 && eff.once.is_some() {
                                self.mark_used(src, def, e);
                            }
                            if payment || stage == 3 || matches!(self.stack.last(), Some(Task::DestroyGroup { protection, .. }) if !protection.affected.is_empty()) {
                                self.stack.push(Task::Replace { player, target, leaving, tried, payment, applying: true, order: order.clone() });
                            }
                            self.stack.push(Task::Effect(EffectTask { player, source: src, def, effect: e, stage, action: 0, sub: 0, chosen: Some(target), number: None, expiry_group: None }));
                            if let Some(c) = &eff.cost {
                                self.pay_cost(player, c, src);
                            }
                        }
                    }
                    if !applied {
                        // 8-1-3-4-1: declined; the next replacement effect may still apply, else the card leaves.
                        self.continue_replacement(player, target, leaving, tried, payment, order);
                    }
                }
            }
            (Purpose::BufferToLibrary, Opt::Card(h)) => {
                // rule 3-1-7 / 11-2-1: a Life card to the top of the deck (a move between secret areas, as the ruleset reveals them)
                if let Some((o, z, i)) = self.locate(h) {
                    self.move_card(o, z, i, h, roles.library, true);
                }
                self.top_effect().sub += 1;
            }
            (Purpose::BufferOrder, Opt::Card(h)) => {
                let t = *self.top_effect();
                if let (Block::ArrangeBuffer { to_deck, .. }, Some(dz)) = (&game.cards[t.def].effects[t.effect].actions[t.action], game.ruleset.damage_zone) {
                    let k = (t.sub - to_deck) as usize;
                    if let Some((o, z, i)) = self.locate(h).filter(|&(_, z, _)| z == dz) {
                        let c = self.players[o].zones[z].remove(i);
                        let at = k.min(self.players[o].zones[z].len());
                        self.players[o].zones[z].insert(at, c);
                    }
                }
                self.top_effect().sub += 1;
            }
            (Purpose::LookBuffer, Opt::Mode(k)) => {
                if k == 0 {
                    self.finish_action();
                } else {
                    crate::cov::hit("look-life");
                    self.top_effect().sub = k as u32;
                }
            }
            (Purpose::BufferPlace, o) => {
                let t = *self.top_effect();
                self.finish_action();
                if o == Opt::No {
                    // Rule 3-10-2 / 1-3-2: the card goes to the bottom of the same Life area as it is (face down stays face down)
                    if let (Some(dz), Some(p)) = (game.ruleset.damage_zone, buffer_owner(&self.ctx(), t.player, t.sub)) {
                        if !self.players[p].zones[dz].is_empty() {
                            crate::cov::hit("look-life-to-bottom");
                            let c = self.players[p].zones[dz].remove(0);
                            self.players[p].zones[dz].push(c);
                        }
                    }
                }
            }
            (Purpose::DelayedOrder, Opt::Mode(k)) if matches!(self.stack.last(), Some(Task::Battle { .. })) => {
                if let Some((p, due)) = delayed_due_at(&self.ctx(), self.turn, DelayedAt::EndOfBattle) {
                    if p == prompt.player && k < due.len() {
                        self.run_delayed(p, due[k]);
                    }
                }
            }
            (Purpose::DelayedOrder | Purpose::EndPhaseOrder, Opt::Mode(index)) => {
                if let Some((player, due)) = ending_processes(&self.ctx()) {
                    if let Some(&process) = due.get(index) {
                        self.run_end_process(player, process);
                    }
                }
            }
            (Purpose::ReplacementOrder, Opt::Mode(index)) => {
                if let Some((_, options)) = self.replacement_order()
                    && let Some(Task::Replace { order: Some(progress), .. }) = self.stack.last_mut()
                {
                    progress.selected = options.get(index).copied();
                } else if let Some(candidate) = self.group_replacement_order().into_iter().nth(index) {
                    self.start_group_replacement(candidate);
                }
            }
            (Purpose::Order, Opt::Trigger { card, effect }) => {
                if let Some(Task::Order { chosen, rest, .. }) = self.stack.last_mut() {
                    if let Some(i) = rest.iter().position(|t| t.source == card && t.effect == effect) {
                        let t = rest.remove(i);
                        chosen.push(t);
                    }
                }
            }
            (Purpose::TakeTop, o) => {
                let t = *self.top_effect();
                let block = &game.cards[t.def].effects[t.effect].actions[t.action];
                let Block::LookTop { take, play, .. } = block else {
                    unreachable!("a look-top question belongs to a look-top block");
                };
                let player = prompt.player;
                let LookPhase::Take(k) = look_phase(t.sub) else { unreachable!("a take question is asked in the take phase") };
                let remaining = look_remaining(&self.ctx(), player, block, t.number, k);
                if deferred_look(&game.ruleset, block) {
                    if let Opt::Card(handle) = o {
                        self.picked.push(handle);
                        if k + 1 < *take && remaining > 1 {
                            self.top_effect().sub = LOOK_TAKEN | (k + 1);
                            return;
                        }
                    }
                    self.finish_look_selection(t, block);
                    return;
                }
                let Opt::Card(h) = o else {
                    self.look_rest(remaining);
                    return;
                };
                let lib = roles.library;
                let i = self.players[player].zones[lib][..remaining].iter().position(|c| c.handle == h).expect("the taken card is among the top cards");
                if *play {
                    // The card to play waits just below the rest and is played once the rest is placed (rule 8-6-3: what its
                    // playing sets off waits for this effect to finish, so nothing it does can meet the cards looked at).
                    crate::cov::hit("look-play");
                    let c = self.players[player].zones[lib].remove(i);
                    self.players[player].zones[lib].insert(remaining - 1, c);
                    self.refresh_known(player);
                    self.top_effect().chosen = Some(h);
                    if *take > 1 {
                        // Several cards to play: the effect remembers how many were taken (each waits just above the one taken
                        // before it, below the rest); the next one is asked for while cards remain.
                        crate::cov::hit("look-play-several");
                        self.top_effect().number = Some(k as i64 + 1);
                        if k + 1 < *take && remaining > 1 {
                            self.top_effect().sub = LOOK_TAKEN | (k + 1);
                            return;
                        }
                    }
                    self.look_rest(remaining - 1);
                    return;
                }
                self.move_look_take(player, h, block);
                if k + 1 < *take && remaining > 1 {
                    self.top_effect().sub = LOOK_TAKEN | (k + 1);
                } else {
                    self.look_rest(remaining - 1);
                }
            }
            (Purpose::BottomOrder, Opt::Card(h)) => {
                let player = prompt.player;
                let t = *self.top_effect();
                let lib = &mut self.players[player].zones[roles.library];
                let i = lib[..(t.sub as usize).min(lib.len())].iter().position(|c| c.handle == h).expect("the card is among those still to place");
                let reordered = i + 1 != lib.len();
                let mut c = lib.remove(i);
                c.face_up = false;
                lib.push(c);
                if reordered {
                    self.set_setup_deck_changed(player, roles.library, true);
                }
                self.forget_effect_reveal(h);
                let ps = &mut self.players[player];
                ps.known_bottom.retain(|x| *x != h);
                ps.known_bottom.push(h);
                self.refresh_known(player);
                if t.sub <= 1 {
                    self.look_done();
                } else {
                    self.top_effect().sub = t.sub - 1;
                }
            }
            (Purpose::Search, o) => {
                let t = *self.top_effect();
                let Block::Search { filter, to, shuffle } = &game.cards[t.def].effects[t.effect].actions[t.action] else {
                    unreachable!("a search question belongs to a search block");
                };
                let player = prompt.player;
                if let Opt::Card(h) = o {
                    let i = self.players[player].zones[filter.zone].iter().position(|c| c.handle == h).expect("the found card is in the zone");
                    let c = self.take_from(player, filter.zone, i);
                    self.put_moved(player, filter.zone, *to, c, false);
                }
                if *shuffle {
                    self.shuffle_zone(player, filter.zone);
                }
                self.finish_action();
            }
            _ => unreachable!("prompt purpose and option do not match"),
        }
    }

    /// Where a card is: `(seat, zone, position)`.
    pub(crate) fn locate(&self, handle: Handle) -> Option<(usize, usize, usize)> {
        self.ctx().find(handle)
    }

    /// The two cards of a battle wherever they now are (a card that left play during the battle is still found), for the
    /// end-of-battle effects of the card that is still in play (rule 7-1-5-2). `None` when the target is a player.
    fn battle_parties(&self, player: usize, source: Handle, target: TargetRef) -> Option<[(usize, Handle, usize); 2]> {
        let (ao, az, source_index) = self.locate(source)?;
        if ao != player {
            return None;
        }
        let TargetRef::Unit(dh) = target else { return None };
        let (o, z, i) = self.locate(dh)?;
        Some([(ao, source, self.players[ao].zones[az][source_index].def), (o, dh, self.players[o].zones[z][i].def)])
    }

    /// The two units of a battle, if it can be carried out: the attacker and the unit it attacks, both still in a
    /// fighting zone of their owners. `None` when either has left (rule 7-1-1-4 and the like: the battle ends with no result)
    /// or when the target is a player rather than a unit.
    fn battle_sides(&self, player: usize, source: Handle, target: TargetRef) -> Option<[(usize, Handle, usize); 2]> {
        let ctx = self.ctx();
        let fighters = |z: usize| ctx.fighter_zones().any(|f| f == z);
        let (ao, az, source_index) = self.locate(source)?;
        if ao != player || !fighters(az) {
            return None;
        }
        let TargetRef::Unit(dh) = target else { return None };
        let (o, z, i) = self.locate(dh)?;
        if !fighters(z) {
            return None;
        }
        Some([(ao, source, self.players[ao].zones[az][source_index].def), (o, dh, self.players[o].zones[z][i].def)])
    }

    /// The battle is over: each of its two units that is still in play reacts to the unit it fought (`on-battle-end`).
    fn fire_battle_end(&mut self, sides: [(usize, Handle, usize); 2]) {
        // each unit fought the other (rule 7-1-5: the battle has ended)
        for k in 0..2 {
            let ((o, h, _), (oo, _, od)) = (sides[k], sides[1 - k]);
            self.mark_turn(o, MarkKind::Battled, od, Some(h), oo);
        }
        if self.game.0.trigger_mask & Trigger::OnBattleEnd.bit() == 0 {
            return;
        }
        let game = self.game.0.clone();
        let mut found: Vec<EffectTask> = Vec::new();
        for k in 0..2 {
            let (o, h, d) = sides[k];
            let (oo, _, od) = sides[1 - k];
            let Some((so, sz, _)) = self.locate(h) else { continue };
            if so != o || !self.ctx().is_unit_zone(sz) || self.ctx().trigger_negated(o, Trigger::OnBattleEnd) {
                continue;
            }
            let ctx = self.ctx();
            for (i, e) in game.cards[d].effects.iter().enumerate().rev() {
                if e.trigger != Trigger::OnBattleEnd {
                    continue;
                }
                let ok = e.when.as_ref().is_none_or(|f| ctx.side_ok(o, oo, f.side) && f.matches_def(&game, od));
                if ok && !(e.once.is_some() && self.is_used(h, d, i)) {
                    // "the opponent's Character you battled with" is "that card" for the reaction
                    let chosen = e.actions.iter().any(|b| b.refers_to_that_card()).then_some(sides[1 - k].1);
                    found.push(EffectTask { player: o, source: h, def: d, effect: i, stage: 0, action: 0, sub: 0, chosen, number: None, expiry_group: None });
                }
            }
        }
        // The turn player's units first (they resolve first with `turn-player-first`; otherwise the fixed order).
        self.queued.extend(found);
    }

    fn resolve_battle(&mut self, player: usize, source: Handle, target: TargetRef, action: usize, bonus: i64) {
        let game = self.game.0.clone();
        let rs = &game.ruleset;
        let board = rs.roles.board;
        let ActionDef::Attack { stat, hit, defence, rules, .. } = &rs.actions[action] else { return };
        let Some((ao, az, source_index)) = self.locate(source) else { return };
        if ao != player || !(az == board || Some(az) == rs.roles.primary_unit) {
            return; // the attacker has left play (rule 7-1-1-4 and the like): the battle ends with no result
        }
        let ctx = self.ctx();
        let attacker = &self.players[ao].zones[az][source_index];
        let power = ctx.stat(ao, az, attacker, *stat);
        let double = ctx.has_flag(ao, az, attacker, FlagMeaning::DoubleHit);
        let discard_damage_cards = ctx.has_flag(ao, az, attacker, FlagMeaning::DiscardDamageCards);
        let hits = |n: u32| if double { n.saturating_mul(2) } else { n };
        match target {
            TargetRef::Player(o) => {
                if !self.alive[o] {
                    return;
                }
                match hit {
                    PlayerHit::Counter(c) => {
                        let v = self.players[o].counters[*c].saturating_sub(power.saturating_sub(bonus).max(0));
                        self.set_counter(o, *c, v);
                    }
                    PlayerHit::Damage(n) => {
                        if power >= defence.saturating_add(bonus) {
                            self.deal_damage_by(o, hits(*n), discard_damage_cards, player, Some(source));
                        }
                    }
                }
            }
            TargetRef::Unit(dh) => {
                let Some((o, zi, di)) = self.locate(dh) else { return };
                let dpower = ctx.stat(o, zi, &self.players[o].zones[zi][di], *stat).saturating_add(bonus);
                if Some(zi) == rs.roles.primary_unit {
                    // A leader that is hit takes damage instead of being destroyed.
                    if let PlayerHit::Damage(n) = hit {
                        if self.alive[o] && power >= dpower {
                            self.deal_damage_by(o, hits(*n), discard_damage_cards, player, Some(source));
                        }
                    }
                    return;
                }
                if zi != board {
                    return;
                }
                let (mut kill_defender, mut kill_attacker) = (false, false);
                if rules.destroys {
                    match power.cmp(&dpower) {
                        std::cmp::Ordering::Greater => kill_defender = true,
                        std::cmp::Ordering::Less => kill_attacker = true,
                        std::cmp::Ordering::Equal => match rules.on_tie {
                            TieRule::DestroyBoth => (kill_defender, kill_attacker) = (true, true),
                            TieRule::DestroyNone => {}
                            TieRule::AttackerSurvives => kill_defender = true,
                            TieRule::DefenderSurvives => kill_attacker = true,
                        },
                    }
                }
                if !rules.attacker_destroyable {
                    kill_attacker = false;
                }
                let dinst = &self.players[o].zones[zi][di];
                if kill_attacker && ctx.has_flag(ao, az, attacker, FlagMeaning::CannotBeDestroyedInBattle) {
                    crate::cov::hit("status-indestructible");
                    kill_attacker = false;
                }
                if kill_attacker && ctx.protected_vs(ao, az, attacker, FlagMeaning::CannotBeDestroyedInBattle, Some((o, zi, dinst))) {
                    crate::cov::hit("protected-vs-in-battle");
                    kill_attacker = false;
                }
                if kill_defender && ctx.has_flag(o, zi, dinst, FlagMeaning::CannotBeDestroyedInBattle) {
                    crate::cov::hit("status-indestructible");
                    kill_defender = false;
                }
                // Rule 7-1-4-1-2 with 1-3-3: a protection against the card it battles (an attribute, a Leader, ...)
                if kill_defender && ctx.protected_vs(o, zi, dinst, FlagMeaning::CannotBeDestroyedInBattle, Some((ao, az, attacker))) {
                    crate::cov::hit("protected-vs-in-battle");
                    kill_defender = false;
                }
                // The attacker goes first, then the defender (see the documented trigger order).
                if kill_attacker {
                    self.try_destroy(player, source, true);
                }
                if kill_defender {
                    self.try_destroy(o, dh, true);
                }
            }
        }
    }
}

/// The phases of a look-top block, kept in the effect task's `sub`: taking (`Take(k)`, k cards taken; `sub` 0 is `Take(0)`),
/// ordering the rest for the bottom (`Bottom(left)`, the plain number), the top-or-bottom question (`End(m)`), and arranging
/// the `m` cards on top from the top down (`Arrange(m, left)`).
pub(crate) const LOOK_TAKEN: u32 = 1 << 30;
pub(crate) const APPLY_SELECTION: u8 = 4;
pub(crate) const COUNT_SELECTED_MOVE: u32 = 2;
pub(crate) const LOOK_END: u32 = 1 << 29;
pub(crate) const LOOK_ARRANGE: u32 = 1 << 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LookPhase {
    Take(u32),
    Bottom(u32),
    End(usize),
    Arrange(usize, usize),
}

pub(crate) fn look_phase(sub: u32) -> LookPhase {
    if sub == 0 {
        LookPhase::Take(0)
    } else if sub & LOOK_TAKEN != 0 {
        LookPhase::Take(sub & !LOOK_TAKEN)
    } else if sub & LOOK_END != 0 {
        LookPhase::End((sub & !LOOK_END) as usize)
    } else if sub & LOOK_ARRANGE != 0 {
        let v = sub & !LOOK_ARRANGE;
        LookPhase::Arrange((v >> 12) as usize, (v & 0xfff) as usize)
    } else {
        LookPhase::Bottom(sub)
    }
}

/// How many of the cards looked at are still on top of the library after `taken` were taken.
pub(crate) fn look_remaining(ctx: &Ctx, player: usize, block: &Block, number: Option<i64>, taken: u32) -> usize {
    let Block::LookTop { play, .. } = block else { return 0 };
    let count = look_count(block, number) as usize;
    let len = ctx.players[player].zones[ctx.game.ruleset.roles.library].len();
    if *play || deferred_look(&ctx.game.ruleset, block) {
        // a card taken to play stays in the library (just below the cards still looked at)
        count.min(len).saturating_sub(taken as usize)
    } else {
        count.min(len + taken as usize).saturating_sub(taken as usize)
    }
}

fn deferred_look(ruleset: &Ruleset, block: &Block) -> bool {
    ruleset.select_before_resolving && matches!(block, Block::LookTop { take: 2.., .. })
}

/// How many cards a look-top block looks at: its `count`, or with `count_up_to` the number the player chose.
pub(crate) fn look_count(block: &Block, number: Option<i64>) -> u32 {
    match block {
        Block::LookTop { count, count_up_to, .. } => {
            if *count_up_to {
                number.unwrap_or(0).clamp(0, *count as i64) as u32
            } else {
                *count
            }
        }
        _ => 0,
    }
}

/// The options of a take question of a look-top block after `taken` cards were taken: the cards still looked at that match the
/// filter (and, for a card to play, that can be played), and `No` when the player may stop (a filter, or an "up to" take).
pub(crate) fn look_take_options(ctx: &Ctx, player: usize, block: &Block, number: Option<i64>, taken: u32) -> Vec<Opt> {
    let Block::LookTop { filter, optional, play, .. } = block else { return Vec::new() };
    let lib = ctx.game.ruleset.roles.library;
    let deferred = deferred_look(&ctx.game.ruleset, block);
    let n = look_remaining(ctx, player, block, number, taken) + if deferred { taken as usize } else { 0 };
    let zone = &ctx.players[player].zones[lib];
    let mut options: Vec<Opt> = zone[..n.min(zone.len())]
        .iter()
        .filter(|c| (!deferred || !ctx.picked.contains(&c.handle)) && filter.as_ref().is_none_or(|f| ctx.matches(player, lib, c, f)) && (!*play || (ctx.game.cards[c.def].needs.is_empty() && ctx.may_play(player, lib, c, Some(PlayCost::Free)))))
        .map(|c| Opt::Card(c.handle))
        .collect();
    if filter.is_some() || *optional {
        options.push(Opt::No);
    }
    options
}

/// The options of an arranging question: the `left` cards of the `m` looked at that are not placed yet (the placed ones are
/// above them, in order).
pub(crate) fn arrange_options(ctx: &Ctx, player: usize, m: usize, left: usize) -> Vec<Opt> {
    let zone = &ctx.players[player].zones[ctx.game.ruleset.roles.library];
    if left > m || m > zone.len() {
        return Vec::new();
    }
    zone[m - left..m].iter().map(|c| Opt::Card(c.handle)).collect()
}

/// The cards kept by `select` blocks that may be played now (a card of the controller in a zone that is not a unit zone, playable by
/// an effect): the options of a `play` of source `picked`.
pub(crate) fn picked_play_options(ctx: &Ctx, player: usize) -> Vec<Opt> {
    ctx.picked
        .iter()
        .filter(|&&h| {
            ctx.find(h).is_some_and(|(o, z, i)| {
                let inst = &ctx.players[o].zones[z][i];
                let def = &ctx.game.cards[inst.def];
                o == player && !ctx.is_unit_zone(z) && ctx.is_unit_zone(ctx.game.ruleset.kinds[def.kind].play_to) && def.needs.is_empty() && !def.is_response_only() && ctx.may_play(o, z, inst, Some(PlayCost::Free)) && !ctx.no_play_by_effect(inst)
            })
        })
        .map(|&h| Opt::Card(h))
        .collect()
}

/// The options of the ordering question that follows: the `left` cards still on top of the library.
pub(crate) fn order_options(ctx: &Ctx, player: usize, left: usize) -> Vec<Opt> {
    let lib = ctx.game.ruleset.roles.library;
    let zone = &ctx.players[player].zones[lib];
    zone[..left.min(zone.len())].iter().map(|c| Opt::Card(c.handle)).collect()
}

/// The options of a search question: the cards of the searched zone that match, and `No`.
pub(crate) fn search_options(ctx: &Ctx, player: usize, filter: &Filter) -> Vec<Opt> {
    let mut options: Vec<Opt> = ctx.players[player].zones[filter.zone].iter().filter(|c| ctx.matches(player, filter.zone, c, filter)).map(|c| Opt::Card(c.handle)).collect();
    options.push(Opt::No);
    options
}

/// The cards of the player's hand that may be discarded to pay a discard cost.
pub(crate) fn attack_payment_cost(game: &Game, flags: &[usize], legacy_discard: u32) -> Option<Cost> {
    if flags.is_empty() { return None; }
    let mut parts = Vec::new();
    if legacy_discard > 0 {
        parts.push(Cost::Discard { filter: Filter::new(Side::SelfSide, game.ruleset.roles.hand), count: legacy_discard });
    }
    for &flag in flags {
        match game.ruleset.flags.get(flag)?.attack_cost.as_ref()? {
            Cost::Multi(multi) => parts.extend(multi.iter().cloned()),
            part => parts.push(part.clone()),
        }
    }
    Some(Cost::Multi(parts))
}

pub(crate) fn cost_step(ctx: &Ctx, player: usize, source: Handle, cost: &Cost, cursor: CostCursor) -> CostStep {
    let parts = cost.question_parts();
    let Some(whole) = parts.get(cursor.part).copied() else { return CostStep::Done; };
    let ask = |purpose, options, auto| CostStep::Ask(Prompt { player, purpose, options, auto });
    if matches!(whole, Cost::Either(_)) && cursor.sub >> ALT_SHIFT == 0 {
        let options = cost_alternative_options(ctx, player, whole, Some(source));
        if options.is_empty() { return CostStep::Failed; }
        crate::cov::hit("cost-alternative-asked");
        return ask(Purpose::CostAlternative, options, false);
    }
    let (part, progress) = whole.active(cursor.sub);
    match part {
        Cost::Discard { filter, count } if progress < *count => {
            let options = cost_discard_options(ctx, player, filter);
            if options.is_empty() { CostStep::Failed } else { ask(Purpose::CostDiscard, options, false) }
        }
        Cost::Choose { block, count, order } => {
            if progress < *count {
                let options = cost_choose_options(ctx, player, block, Some(source));
                if options.is_empty() { return CostStep::Failed; }
                let auto = block.selector().is_some_and(|selector| !pick_is_hidden(ctx, selector));
                return ask(Purpose::CostPick, options, auto);
            }
            if give_from_pool_choice(block, true) && progress == 1 {
                let options = pool_give_options(ctx, block, cursor.chosen);
                return if options.is_empty() { CostStep::Failed } else { ask(Purpose::CostPick, options, true) };
            }
            if *order {
                let extra = cost.order_extra(ctx.game.ruleset.roles.library);
                let (total, left) = (*count + extra, (2 * *count + extra).saturating_sub(progress));
                if left > 0 {
                    let options = cost_order_options(ctx, player, total, left);
                    if left >= 2 && options.len() == left as usize {
                        return ask(Purpose::BottomOrder, options, false);
                    }
                    if left == 1 {
                        if let Some(&Opt::Card(handle)) = options.first() { return CostStep::PlaceLast(handle); }
                    }
                }
            }
            CostStep::Next
        }
        Cost::BufferCards { to, .. } if progress == 0 => {
            let options = top_or_bottom_options(ctx, player, *to);
            match options.as_slice() {
                [] => CostStep::Failed,
                [choice] => CostStep::TakeBuffer { to: *to, bottom: *choice == Opt::No },
                _ => ask(Purpose::TopOrBottom, options, false),
            }
        }
        Cost::TurnBuffer { up, from: BufferEnd::Either, .. } if progress == 0 => {
            let options = turn_end_options(ctx, player, *up);
            match options.as_slice() {
                [] => CostStep::Failed,
                [choice] => CostStep::TurnBuffer { up: *up, bottom: *choice == Opt::No },
                _ => ask(Purpose::TopOrBottom, options, false),
            }
        }
        Cost::ReturnChosen { count, or_more } => {
            let mut options = return_options(ctx, player, false);
            if progress < *count {
                if options.is_empty() { return CostStep::Failed; }
            } else if *or_more && !options.is_empty() {
                options.push(Opt::No);
            } else {
                return CostStep::ReturnFinished(progress);
            }
            crate::cov::hit("cost-return-chosen-asked");
            ask(Purpose::ReturnResource, options, true)
        }
        Cost::DetachChosen { count } if progress < *count => {
            let options = given_options(ctx, player, None);
            if options.is_empty() { return CostStep::Failed; }
            crate::cov::hit("cost-detach-chosen");
            ask(Purpose::MoveGiven, options, true)
        }
        _ => CostStep::Next,
    }
}

pub(crate) fn cost_discard_options(ctx: &Ctx, player: usize, filter: &Filter) -> Vec<Opt> {
    let hand = ctx.game.ruleset.roles.hand;
    ctx.players[player].zones[hand].iter().filter(|c| ctx.matches(player, hand, c, filter)).map(|c| Opt::Card(c.handle)).collect()
}

/// Can the player pay the cost (with the card `source` as its own card, where the cost needs one)?
pub(crate) fn can_pay_cost_in(ctx: &Ctx, p: usize, cost: &Cost, source: Option<Handle>) -> bool {
    match cost {
        Cost::Counter { counter, amount } => ctx.players[p].counters[*counter] >= *amount,
        Cost::Rest { zone, amount } => can_pay(&ctx.players[p], Pay::Rest(*zone), *amount),
        Cost::Discard { filter, count } => cost_discard_options(ctx, p, filter).len() as u64 >= *count as u64,
        Cost::RestSelf => source.and_then(|h| ctx.find(h)).is_some_and(|(o, z, i)| o == p && ctx.is_unit_zone(z) && !ctx.players[o].zones[z][i].rested && !ctx.cannot_rest(o, z, &ctx.players[o].zones[z][i], false)),
        Cost::ReturnAttached { amount } => {
            ctx.game.ruleset.roles.resource_deck.is_some()
                && source.and_then(|h| ctx.find(h)).is_some_and(|(o, z, i)| o == p && ctx.players[o].zones[z][i].attached.len() as i64 >= *amount)
        }
        Cost::ReturnChosen { count, .. } => resources_on_field(ctx, p) >= *count as usize,
        Cost::ReturnResources { amount } => {
            let rs = &ctx.game.ruleset;
            match (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) {
                (Some(_), Some(ActionDef::Attach { pool, .. })) => {
                    let have = ctx.players[p].zones[*pool].len() + ctx.players[p].zones.iter().flatten().map(|c| c.attached.len()).sum::<usize>();
                    have as i64 >= *amount
                }
                _ => false,
            }
        }
        Cost::MoveSelf { test, .. } => source.and_then(|h| ctx.find(h)).is_some_and(|(o, z, i)| {
            o == p
                && ctx.is_unit_zone(z)
                && Some(z) != ctx.game.ruleset.roles.primary_unit
                && test.as_ref().is_none_or(|f| f.kind_ok(ctx.game.cards[ctx.players[o].zones[z][i].def].kind) && ctx.matches_with_any_zone(o, z, &ctx.players[o].zones[z][i], f))
        }),
        Cost::Choose { block, count, .. } => cost_choose_options(ctx, p, block, source).len() as u64 >= *count as u64,
        // a `no-life-to-hand` rule: the cost (part of the player's own effect) cannot be paid (rule 1-3-3)
        Cost::BufferCards { count, from, to } => ctx.game.ruleset.damage_zone.is_some_and(|dz| {
            let zone = &ctx.players[p].zones[dz];
            let can_move = |card| !ctx.redirects_buffer_hand_move(p, dz, *to, card);
            zone.len() >= *count as usize && !ctx.buffer_to_hand_barred(p, p, dz, *to) && match from {
                BufferEnd::Top => zone.iter().take(*count as usize).all(can_move),
                BufferEnd::Bottom => zone.iter().rev().take(*count as usize).all(can_move),
                BufferEnd::Either => !top_or_bottom_options(ctx, p, *to).is_empty(),
            }
        }),
        Cost::AllBufferCards { to, nonempty } => ctx.game.ruleset.damage_zone.is_some_and(|dz| {
            let zone = &ctx.players[p].zones[dz];
            (!*nonempty || !zone.is_empty()) && !ctx.buffer_to_hand_barred(p, p, dz, *to)
                && zone.iter().all(|card| !ctx.redirects_buffer_hand_move(p, dz, *to, card))
        }),
        Cost::Mill { count } => ctx.players[p].zones[ctx.game.ruleset.roles.library].len() as u64 >= *count as u64,
        Cost::ReturnActiveResources { amount } => {
            let rs = &ctx.game.ruleset;
            match rs.attach.map(|i| &rs.actions[i]) {
                Some(ActionDef::Attach { pool, .. }) if rs.roles.resource_deck.is_some() => ctx.players[p].zones[*pool].iter().filter(|c| !c.rested).count() as i64 >= *amount,
                _ => false,
            }
        }
        Cost::TurnBuffer { count, up, from } => ctx.game.ruleset.damage_zone.is_some_and(|dz| {
            let z = &ctx.players[p].zones[dz];
            // rule 1-3-2-1: a card already in that state cannot be turned, so the cards at that end must all be in the other state
            z.len() as u64 >= *count as u64
                && match from {
                    BufferEnd::Top => z.iter().take(*count as usize).all(|c| c.face_up != *up),
                    BufferEnd::Bottom => z.iter().rev().take(*count as usize).all(|c| c.face_up != *up),
                    BufferEnd::Either => !turn_end_options(ctx, p, *up).is_empty(),
                }
        }),
        Cost::Multi(v) => v.iter().all(|c| can_pay_cost_in(ctx, p, c, source)),
        Cost::Either(v) => v.iter().any(|c| can_pay_cost_in(ctx, p, c, source)),
        Cost::DetachChosen { count } => ctx.unit_zones().map(|z| ctx.players[p].zones[z].iter().map(|c| c.attached.len()).sum::<usize>()).sum::<usize>() >= *count as usize,
    }
}

/// Cards given to `p`'s units that may be chosen next (the latest one on each unit, units in zone order; the cards are alike), leaving
/// out the unit `except`.
pub(crate) fn given_options(ctx: &Ctx, p: usize, except: Option<Handle>) -> Vec<Opt> {
    ctx.unit_zones().flat_map(|z| ctx.players[p].zones[z].iter()).filter(|c| Some(c.handle) != except).filter_map(|c| c.attached.last().map(|a| Opt::Card(a.handle))).collect()
}

/// The question of a `move-given` block for the effect task `t`: which unit (progress 0: the units that could be given a card), then
/// which given card next, or no more (`Opt::No`). `None`: nothing (more) to ask.
pub(crate) fn move_given_options(ctx: &Ctx, t: &EffectTask, block: &Block) -> Option<Vec<Opt>> {
    let Block::MoveGiven { sel, count } = block else { return None };
    if t.sub == 0 {
        let o: Vec<Opt> = ctx.candidates_for(t.player, sel, block, Some(t.source)).into_iter().filter(|&(_, h)| !given_options(ctx, t.player, Some(h)).is_empty()).map(|(_, h)| Opt::Card(h)).collect();
        return (!o.is_empty()).then_some(o);
    }
    let target = t.chosen.filter(|&h| ctx.find(h).is_some_and(|(_, z, _)| ctx.is_unit_zone(z)))?;
    if t.sub > *count {
        return None;
    }
    let mut o = given_options(ctx, t.player, Some(target));
    if o.is_empty() {
        return None;
    }
    o.push(Opt::No);
    Some(o)
}

/// The alternatives of a cost with alternatives that can be paid now (`Opt::Mode(k)`: the k-th).
pub(crate) fn cost_alternative_options(ctx: &Ctx, p: usize, cost: &Cost, source: Option<Handle>) -> Vec<Opt> {
    let Cost::Either(v) = cost else { return Vec::new() };
    v.iter().enumerate().filter(|(_, c)| can_pay_cost_in(ctx, p, c, source)).map(|(k, _)| Opt::Mode(k)).collect()
}

/// The cards the player may choose next to pay a `choose` cost part (the cards the part's block can act on).
pub(crate) fn cost_choose_options(ctx: &Ctx, p: usize, block: &Block, source: Option<Handle>) -> Vec<Opt> {
    let Some(sel) = block.selector() else { return Vec::new() };
    let mut v: Vec<Opt> = ctx.block_candidates(p, sel, block, source, true).into_iter().map(|(_, h)| Opt::Card(h)).collect();
    if let Block::SetRest { rested, .. } = block {
        v.retain(|option| match option {
            Opt::Card(handle) => ctx.find(*handle).is_some_and(|(owner, zone, index)| ctx.players[owner].zones[zone][index].rested != *rested),
            _ => false,
        });
    }
    if let Block::Move { to, .. } = block {
        v.retain(|option| match option {
            Opt::Card(handle) => ctx.find(*handle).is_some_and(|(owner, zone, index)| {
                !ctx.redirects_buffer_hand_move(owner, zone, *to, &ctx.players[owner].zones[zone][index])
            }),
            _ => true,
        });
    }
    // "give 2 active DON!! cards to 1 of your ...": exactly that many go to the unit, so it must be able to take them all
    if let Block::Give { count, .. } = block {
        if *count > 1 {
            let rs = &ctx.game.ruleset;
            if let Some(ActionDef::Attach { pool, max_per_unit, .. }) = rs.attach.map(|i| &rs.actions[i]) {
                let active = ctx.players[p].zones[*pool].iter().filter(|c| !c.rested).count();
                v.retain(|o| match o {
                    Opt::Card(h) => ctx.find(*h).is_some_and(|(o, z, i)| o == p && active >= *count as usize && (ctx.players[o].zones[z][i].attached.len() + *count as usize) as u64 <= *max_per_unit as u64),
                    _ => true,
                });
            }
        }
    }
    v
}

/// The options of the question that orders the cards a cost part moved to the end of the library: the `left` cards not yet
/// placed, which lie just above the `count - left` already placed.
pub(crate) fn cost_order_options(ctx: &Ctx, p: usize, count: u32, left: u32) -> Vec<Opt> {
    let lib = &ctx.players[p].zones[ctx.game.ruleset.roles.library];
    let n = lib.len();
    let (count, left) = (count as usize, left as usize);
    if count > n || left > count {
        return Vec::new();
    }
    lib[n - count..n - count + left].iter().map(|c| Opt::Card(c.handle)).collect()
}

pub(crate) fn blind_hand_prompt(ctx: &Ctx, controller: usize, sub: u32, block: &Block) -> Option<Prompt> {
    let Block::BlindHand { count, opponent_owns, reorder, .. } = *block else { return None };
    let owner = if opponent_owns { 1 - controller } else { controller };
    let hand = &ctx.players[owner].zones[ctx.game.ruleset.roles.hand];
    if hand.is_empty() || sub >= BLIND_SELECT * 2 {
        return None;
    }
    if reorder && sub < BLIND_SELECT && hand.len() > 1 {
        let start = sub as usize;
        let remaining = hand.get(start..)?.iter().map(|card| Opt::Card(card.handle));
        let options = remaining.chain(std::iter::once(Opt::No)).collect();
        Some(Prompt { player: owner, purpose: Purpose::ArrangeHand, options, auto: false })
    } else {
        let first = (sub & (BLIND_SELECT - 1)) as usize;
        if first > 0 && (first > hand.len() || count < 2 || hand.len() < 2 || sub < BLIND_SELECT) {
            return None;
        }
        let options = (0..hand.len()).filter(|index| index + 1 != first).map(Opt::Mode).collect();
        Some(Prompt { player: 1 - owner, purpose: Purpose::BlindHand, options, auto: false })
    }
}

/// The `how-many` question of a block with `up_to`: who answers and the options (`Mode(0)` to `Mode(m)`, `m` the most cards the
/// block can move now (`source_kind`: the kind of the effect's card, for a rule against readying DON!!); for a draw, 0 or 1 before each card while fewer than `count` were drawn). `None` when there is nothing to ask.
/// Shared by the engine and the save loader.
pub(crate) fn how_many_options(ctx: &Ctx, player: usize, block: &Block, sub: u32, source_kind: usize) -> Option<(usize, Vec<Opt>)> {
    let rs = &ctx.game.ruleset;
    let (who, count) = match block {
        Block::Draw { who, count, up_to: true, .. } | Block::Mill { who, count, up_to: true, .. } => (*who, *count),
        Block::AddToDamage { who, count, up_to: true, .. } | Block::AddResources { who, count, up_to: true, .. } => (*who, *count),
        Block::TakeBuffer { who, count, up_to: true, .. } => (*who, *count),
        Block::SetResources { who, count, up_to: true, .. } => (*who, *count),
        Block::LookTop { count, count_up_to: true, .. } => (Who::SelfPlayer, *count),
        Block::Give { any_state: true, .. } => {
            if sub & GIVE_ASKED != 0 {
                return None;
            }
            let (lo, hi) = give_state_range(ctx, player, block)?;
            return (lo != hi).then(|| (player, (lo..=hi).map(Opt::Mode).collect()));
        }
        _ => return None,
    };
    let p = *ctx.who_players(who, player).first()?;
    if let (Block::TakeBuffer { to, .. }, Some(dz)) = (block, rs.damage_zone) {
        if ctx.buffer_to_hand_barred(player, p, dz, *to) {
            return None;
        }
    }
    // Taking another player's Life cards is the effect controller's choice; the other blocks are done (and chosen) by `who`.
    let asked = if matches!(block, Block::TakeBuffer { .. } | Block::SetResources { .. }) { player } else { p };
    let zones = &ctx.players[p].zones;
    let m = match block {
        Block::Draw { .. } => {
            if sub >= count {
                return None;
            }
            zones[rs.roles.library].len().min(1)
        }
        _ if sub > 0 => return None,
        Block::Mill { .. } => zones[rs.roles.library].len(),
        Block::AddToDamage { from, .. } => {
            if rs.damage_zone.is_none() {
                return None;
            }
            zones[*from].len()
        }
        Block::AddResources { .. } => rs.roles.resource_deck.map_or(0, |rz| zones[rz].len()),
        // the most cards that can change state now, over every player the block names (open information, rule 3-1-4)
        Block::SetResources { rested, who, .. } => {
            let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return None };
            ctx.who_players(*who, player)
                .into_iter()
                .filter(|&q| *rested || q != player || !ctx.no_ready_resources(q, source_kind))
                .map(|q| ctx.players[q].zones[*pool].iter().filter(|c| c.rested != *rested).count())
                .max()
                .unwrap_or(0)
        }
        Block::TakeBuffer { .. } => rs.damage_zone.map_or(0, |dz| zones[dz].len()),
        Block::LookTop { .. } => zones[rs.roles.library].len(),
        _ => return None,
    }
    .min(count as usize);
    if m == 0 {
        return None;
    }
    Some((asked, (0..=m).map(Opt::Mode).collect()))
}

/// The options of the top-or-bottom question of a damage-zone cost part: `Yes` is the top card, `No` the bottom card (one
/// option when the zone holds one card, none when it is empty).
pub(crate) fn top_or_bottom_options(ctx: &Ctx, p: usize, to: usize) -> Vec<Opt> {
    let Some(dz) = ctx.game.ruleset.damage_zone else { return Vec::new() };
    let zone = &ctx.players[p].zones[dz];
    if ctx.buffer_to_hand_barred(p, p, dz, to) {
        return Vec::new();
    }
    let mut options = Vec::new();
    if zone.first().is_some_and(|card| !ctx.redirects_buffer_hand_move(p, dz, to, card)) {
        options.push(Opt::Yes);
    }
    if zone.len() > 1 && zone.last().is_some_and(|card| !ctx.redirects_buffer_hand_move(p, dz, to, card)) {
        options.push(Opt::No);
    }
    options
}

/// The options of the top-or-bottom question of a cost that turns one damage-zone card face up (`up`) or face down: `Yes` is the top
/// card, `No` the bottom card, each only when that card is in the other state (rule 1-3-2-1); one option when the zone holds one card.
pub(crate) fn turn_end_options(ctx: &Ctx, p: usize, up: bool) -> Vec<Opt> {
    let Some(dz) = ctx.game.ruleset.damage_zone else { return Vec::new() };
    let zone = &ctx.players[p].zones[dz];
    let mut options = Vec::new();
    if zone.first().is_some_and(|card| card.face_up != up) {
        options.push(Opt::Yes);
    }
    if zone.len() > 1 && zone.last().is_some_and(|card| card.face_up != up) {
        options.push(Opt::No);
    }
    options
}

/// Does the selector reach a zone the opponent cannot see? Such a pick is always asked (never answered by
/// itself), whatever the number of matches.
pub(crate) fn pick_is_hidden(ctx: &Ctx, sel: &Selector) -> bool {
    sel.filter.zones().any(|z| ctx.game.ruleset.zones[z].visibility != Visibility::Public)
}

/// The next question of an "up to N" selector: who is asked and the options (the candidates, and `No` to
/// stop once enough were picked or nothing is left to pick). `None` when the picks are done, or when there is
/// nothing to ask: a hidden zone is always asked (so the question does not show whether it holds a match).
pub(crate) fn deferred_pick(ruleset: &Ruleset, block: &Block, selector: &Selector) -> bool {
    ruleset.select_before_resolving && !give_from_pool_choice(block, false)
        && (selector.pick.is_some_and(|pick| pick.max > 1)
            || matches!(block, Block::Move { order: true, also: Some(_), .. }) && selector.pick.is_some())
}

pub(crate) fn pick_options(ctx: &Ctx, player: usize, picked: u32, sel: &Selector, pk: Pick, block: &Block, source: Option<Handle>) -> Option<(usize, Vec<Opt>)> {
    if picked >= pk.max {
        return None;
    }
    let who = match sel.chooser {
        Chooser::SelfPlayer => player,
        Chooser::Opponent => *ctx.opponents(player).first()?,
        _ => return None,
    };
    let cands = ctx.candidates_for(player, sel, block, source);
    let hidden = pick_is_hidden(ctx, sel);
    // For an unqualified private batch, the number of cards still available is public.
    let public_count = matches!(block, Block::Move { order: true, private: true, .. }) && sel.filter.tests_no_card();
    if cands.is_empty() && (!hidden || public_count) {
        return None;
    }
    let mut options: Vec<Opt> = cands.into_iter().map(|(_, h)| Opt::Card(h)).collect();
    // Declining an exact pick from a hidden zone hides how many cards matched; a filter that tests nothing about the card
    // (every card there matches, and the count is open, rule 3-1-4) has nothing to hide, so the pick must be made.
    if picked >= pk.min || options.is_empty() || (hidden && ctx.game.ruleset.may_choose_none_from_hidden && !sel.filter.tests_no_card()) {
        options.push(Opt::No);
    }
    Some((who, options))
}

/// The options of a response window for one responder: Pass first, then every card in the
/// window's zone that has an `on-response` effect for this window, can be paid for and has room
/// to enter, then (if the window declares them and there is a battle to change) the units the
/// responder may redirect the attack to and the cards they may discard as counters. `battle` is
/// the attack the window belongs to: its current target and how often it was redirected. Shared
/// by the engine and by the save loader, so a loaded question is checked against exactly what
/// the engine would offer.
fn counter_defender(ctx: &Ctx, target: TargetRef) -> Option<Handle> {
    match target {
        TargetRef::Unit(unit) => Some(unit),
        TargetRef::Player(seat) => ctx.game.ruleset.roles.primary_unit
            .and_then(|zone| ctx.players[seat].zones[zone].first()).map(|unit| unit.handle),
    }
}

pub(crate) fn response_options(ctx: &Ctx, window: usize, seat: usize, battle: Option<(TargetRef, u32, bool)>, legacy_counter_targets: bool) -> Vec<Opt> {
    let rs = &ctx.game.ruleset;
    let cards = &ctx.game.cards;
    let me = &ctx.players[seat];
    let def = &rs.windows[window];
    let mut options = vec![Opt::Pass];
    for c in &me.zones[def.from] {
        let card = &cards[c.def];
        if !card.needs.is_empty() || !card.effects.iter().any(|e| e.trigger == Trigger::OnResponse && e.window == Some(window)) {
            continue;
        }
        if !can_pay(me, def.pay, ctx.stat(seat, def.from, c, def.cost_stat)) {
            continue;
        }
        // rule 4-7-1: using an Event from the hand is playing it, so a `no-play` rule of the player forbids it too
        if !me.rules.is_empty() && !ctx.may_play(seat, def.from, c, None) {
            continue;
        }
        let kind = &rs.kinds[card.kind];
        if let Some(cap) = rs.zones[kind.play_to].capacity {
            if kind.play_to != def.from && me.zones[kind.play_to].len() as u32 >= cap {
                continue;
            }
        }
        options.push(Opt::Card(c.handle));
    }
    if let (Some(rd), Some((target, redirects, _held_blocker))) = (&def.redirect, battle) {
        if redirects < rd.limit && ctx.may_block(seat) {
            for uz in rd.filter.zones() {
                for u in &me.zones[uz] {
                    // CR 10-1-4-1: [Blocker] answers an attack on one of your OTHER cards, so the card under attack is never offered as its own
                    // blocker, however it got the keyword (also not when it was given it during the attack).
                    if target == TargetRef::Unit(u.handle) || (rd.rest && u.rested) || !ctx.matches(seat, uz, u, &rd.filter) {
                        continue;
                    }
                    if ctx.has_flag(seat, uz, u, FlagMeaning::CannotBlock) {
                        crate::cov::hit("status-cannot-block");
                        continue;
                    }
                    if !me.rules.is_empty() && !ctx.may_block_with(seat, uz, u) {
                        continue;
                    }
                    if rd.rest && ctx.cannot_rest(seat, uz, u, false) {
                        crate::cov::hit("status-cannot-be-rested-block");
                        continue;
                    }
                    options.push(Opt::Redirect(u.handle));
                }
            }
        }
    }
    if let (Some(dc), Some((defender, _, _))) = (&def.counter, battle) {
        let defender = counter_defender(ctx, defender);
        let can_counter = !dc.unit_recipients || defender.and_then(|unit| ctx.find(unit)).is_some_and(|(owner, zone, _)| {
            owner == seat && (legacy_counter_targets || ctx.fighter_zones().any(|fighter| fighter == zone))
        });
        for c in &me.zones[dc.from] {
            let bonus = counter_value(ctx, seat, dc, c);
            if bonus > 0 {
                if can_counter {
                    options.push(Opt::Counter(c.handle));
                }
                if legacy_counter_targets && dc.unit_recipients {
                    for zone in ctx.fighter_zones() {
                        for unit in &me.zones[zone] {
                            if Some(unit.handle) != defender {
                                options.push(Opt::CounterTo { card: c.handle, target: unit.handle });
                            }
                        }
                    }
                }
            }
        }
    }
    options
}

/// Who is asked a `may` question and the options: the controller (or their first opponent with `opponent`); `Yes` only while the
/// block's conditions hold (`holds` reads one as a `check` does). Shared by the engine and the save loader.
pub(crate) fn may_options(ctx: &Ctx, t: &EffectTask, block: &Block, holds: impl Fn(&Cond) -> bool) -> (usize, Vec<Opt>) {
    let Block::May { opponent, conditions, .. } = block else { return (t.player, vec![Opt::Yes, Opt::No]) };
    let who = if *opponent { ctx.opponents(t.player).first().copied().unwrap_or(t.player) } else { t.player };
    if conditions.iter().all(holds) { (who, vec![Opt::Yes, Opt::No]) } else { (who, vec![Opt::No]) }
}

/// The counter a card in a counter rule's zone gives: its stat (and second stat) with the continuous effects that reach it there.
pub(crate) fn counter_value(ctx: &Ctx, seat: usize, dc: &DiscardCounter, c: &CardInst) -> i64 {
    let mut bonus = ctx.stat(seat, dc.from, c, dc.stat);
    if let Some(s2) = dc.second_stat {
        bonus = bonus.saturating_add(ctx.stat(seat, dc.from, c, s2));
    }
    bonus
}

/// The player whose effects kept for the end of turn `turn` run next (the turn player first, then the others in seat order) and
/// the positions of those effects in their list. Shared by the engine and the save loader.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndProcess {
    Delayed(usize),
    Expiry(ExpiryOrigin, EndBoundary),
    LegacyExpiry,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EndBoundary {
    Explicit,
    TurnDuration,
}

fn expiry_due(until: u32, turn: u32, origin: Option<ExpiryOrigin>) -> Option<EndBoundary> {
    let (deadline, end_phase) = split_deadline(until);
    if end_phase && deadline <= turn {
        Some(EndBoundary::Explicit)
    } else if !end_phase && origin.is_some() && deadline <= turn.saturating_add(1) {
        Some(EndBoundary::TurnDuration)
    } else {
        None
    }
}

fn expiry_entries(players: &[PlayerState]) -> impl Iterator<Item = (usize, u32, Option<ExpiryOrigin>)> + '_ {
    players.iter().enumerate().flat_map(|(owner, player)| {
        player.rules.iter().map(|rule| (rule.controller, rule.until, rule.origin))
            .chain(player.zones.iter().flatten().flat_map(move |card| {
                card.lasting_mods.iter().map(move |&(_, _, until, origin)| (owner, until, origin))
                    .chain(card.lasting_grants.iter().map(move |&(_, until, origin)| (owner, until, origin)))
                    .chain(card.base_sets.iter().map(move |set| (owner, set.until, set.origin)))
            }))
    })
}

pub(crate) fn ending_processes(ctx: &Ctx) -> Option<(usize, Vec<EndProcess>)> {
    if !ctx.game.ruleset.order_phase_expiries {
        return delayed_due_at(ctx, ctx.turn, DelayedAt::EndOfTurn)
            .map(|(player, due)| (player, due.into_iter().map(EndProcess::Delayed).collect()));
    }
    let mut expiries = vec![std::collections::BTreeSet::new(); ctx.players.len()];
    let mut later = expiries.clone();
    for (owner, until, origin) in expiry_entries(ctx.players) {
        let controller = origin.map_or(owner, |origin| origin.controller);
        match expiry_due(until, ctx.turn, origin) {
            Some(EndBoundary::Explicit) => { expiries[controller].insert(origin); }
            Some(EndBoundary::TurnDuration) => { later[controller].insert(origin); }
            None => {}
        }
    }
    let seats = (0..ctx.n()).map(|offset| (ctx.active + offset) % ctx.n());
    for player in seats.clone() {
        let mut due = ctx.players[player].delayed.iter().enumerate()
            .filter(|(_, delayed)| ctx.alive[player] && delayed.at(ctx.game) == DelayedAt::EndOfTurn && delayed.turn <= ctx.turn)
            .map(|(index, _)| EndProcess::Delayed(index)).collect::<Vec<_>>();
        due.extend(expiries[player].iter().map(|origin| origin.map_or(EndProcess::LegacyExpiry, |origin| EndProcess::Expiry(origin, EndBoundary::Explicit))));
        if !due.is_empty() {
            return Some((player, due));
        }
    }
    for player in seats {
        if !later[player].is_empty() {
            return Some((player, later[player].iter().flatten().map(|&origin| EndProcess::Expiry(origin, EndBoundary::TurnDuration)).collect()));
        }
    }
    None
}

pub(crate) fn ending_prompt(player: usize, due: &[EndProcess]) -> Prompt {
    let purpose = if due.iter().all(|process| matches!(process, EndProcess::Delayed(_))) { Purpose::DelayedOrder } else { Purpose::EndPhaseOrder };
    Prompt { player, purpose, options: (0..due.len()).map(Opt::Mode).collect(), auto: false }
}

/// The same for effects kept for the end of the turn (`EndOfTurn`, those of turn `turn` or earlier) or for the end of the battle
/// in progress (`EndOfBattle`).
pub(crate) fn delayed_due_at(ctx: &Ctx, turn: u32, at: DelayedAt) -> Option<(usize, Vec<usize>)> {
    for p in ctx.each_player(ctx.active) {
        if !ctx.alive[p] {
            continue;
        }
        let due: Vec<usize> = ctx.players[p].delayed.iter().enumerate().filter(|(_, d)| d.at(ctx.game) == at && (at == DelayedAt::EndOfBattle || d.turn <= turn)).map(|(i, _)| i).collect();
        if !due.is_empty() {
            return Some((p, due));
        }
    }
    None
}

/// The options of a `look-life` question: `Mode(0)` (look at none, "up to"), then `Mode(1)` (your own Life) and `Mode(2)` (your
/// opponent's) for each allowed zone that holds a card. Shared by the engine and the save loader.
pub(crate) fn look_buffer_options(ctx: &Ctx, player: usize, block: &Block) -> Vec<Opt> {
    let Block::LookBuffer { mine, theirs } = block else { return Vec::new() };
    let Some(dz) = ctx.game.ruleset.damage_zone else { return Vec::new() };
    let mut options = vec![Opt::Mode(0)];
    if *mine && !ctx.players[player].zones[dz].is_empty() {
        options.push(Opt::Mode(1));
    }
    if *theirs && ctx.opponents(player).first().is_some_and(|&o| !ctx.players[o].zones[dz].is_empty()) {
        options.push(Opt::Mode(2));
    }
    options
}

/// The next question of an `arrange-life` block after `sub` answers: the Life cards still to place at the top of the deck
/// (`LifeToDeck`), then those still to arrange from the top down (`LifeOrder`; the last one needs no question). Shared by the engine
/// and the save loader.
pub(crate) fn arrange_buffer_options(ctx: &Ctx, player: usize, block: &Block, sub: u32) -> Option<(Purpose, Vec<Opt>)> {
    let Block::ArrangeBuffer { theirs, to_deck } = block else { return None };
    let dz = ctx.game.ruleset.damage_zone?;
    let p = if *theirs { *ctx.opponents(player).first()? } else { player };
    let zone = &ctx.players[p].zones[dz];
    if sub < *to_deck {
        if zone.is_empty() {
            return None;
        }
        return Some((Purpose::BufferToLibrary, zone.iter().map(|c| Opt::Card(c.handle)).collect()));
    }
    let k = (sub - to_deck) as usize;
    if zone.len() < k + 2 {
        return None;
    }
    Some((Purpose::BufferOrder, zone[k..].iter().map(|c| Opt::Card(c.handle)).collect()))
}

/// Whose Life a `look-life` block looks at once chosen (`sub` 1: the controller's, 2: the opponent's).
pub(crate) fn buffer_owner(ctx: &Ctx, player: usize, sub: u32) -> Option<usize> {
    match sub {
        1 => Some(player),
        2 => ctx.opponents(player).first().copied(),
        _ => None,
    }
}

/// The options of the `life-place` question: the top card of the chosen Life (keep it on top) and `No` (to the bottom).
pub(crate) fn buffer_place_options(ctx: &Ctx, player: usize, sub: u32) -> Option<Vec<Opt>> {
    let dz = ctx.game.ruleset.damage_zone?;
    let p = buffer_owner(ctx, player, sub)?;
    let top = ctx.players[p].zones[dz].first()?;
    Some(vec![Opt::Card(top.handle), Opt::No])
}

/// Could paying the cost depend on cards a player cannot see (a hand card of some kind)? A filter every card of the pack passes is
/// no such test (the hand's size is public).
fn cost_hides(game: &Game, cost: &Cost) -> bool {
    let narrow = |f: &Filter| !(0..game.cards.len()).all(|ci| f.matches_def(game, ci));
    match cost {
        Cost::Discard { filter, .. } => narrow(filter),
        Cost::Choose { block, .. } => block.selector().is_some_and(|sel| sel.filter.zones().any(|z| game.ruleset.zones[z].visibility != Visibility::Public) && narrow(&sel.filter)),
        Cost::Multi(v) => v.iter().any(|c| cost_hides(game, c)),
        _ => false,
    }
}

/// The options of a replacement question (`Purpose::ReplaceInstead`): the player's hand cards (trash it instead), then `No`.
/// Shared by the engine and the save loader.
pub(crate) fn replace_options(ctx: &Ctx, player: usize) -> Vec<Opt> {
    let hand = ctx.game.ruleset.roles.hand;
    let mut options: Vec<Opt> = ctx.players[player].zones[hand].iter().map(|c| Opt::Card(c.handle)).collect();
    options.push(Opt::No);
    options
}

/// Free-function forms of the core interface.
pub fn legal_choices(state: &State) -> Vec<Choice> {
    state.legal_choices()
}
pub fn apply(state: &mut State, choice: Choice) -> Result<(), GameError> {
    state.apply(choice)
}

/// Does the cause of an event (the player whose effect caused it, `None` for a battle or a rule) satisfy an effect's `by`, seen from
/// the effect's controller `q`?
fn by_ok(by: Option<ByWho>, q: usize, cause: Option<usize>, opponents: &[usize]) -> bool {
    match by {
        None => true,
        Some(ByWho::SelfPlayer) => cause == Some(q),
        Some(ByWho::Opponent) => cause.is_some_and(|c| opponents.contains(&c)),
        Some(ByWho::AnyEffect) => cause.is_some(),
    }
}

/// The resource cards player `p` may return next (`return-resources` from the field, rule 8-3-1-6): the first tired and the first
/// untired card of the attach pool, then the latest card attached to each unit (units in zone order). Cards of the same group are
/// interchangeable, so each group is offered once.
pub(crate) fn return_options(ctx: &Ctx, p: usize, active_only: bool) -> Vec<Opt> {
    let rs = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return Vec::new() };
    let mut out = Vec::new();
    let z = &ctx.players[p].zones[*pool];
    // one card of each card in each state (a format's resource variant is told apart from the plain cards)
    for rested in [true, false] {
        let mut seen: Vec<usize> = Vec::new();
        for c in z.iter().filter(|c| c.rested == rested && (!active_only || !rested)) {
            if !seen.contains(&c.def) {
                seen.push(c.def);
                out.push(Opt::Card(c.handle));
            }
        }
    }
    for (zi, zone) in ctx.players[p].zones.iter().enumerate() {
        if active_only {
            break;
        }
        if zi == *pool {
            continue;
        }
        for u in zone {
            // the latest given card of each card
            let mut seen: Vec<usize> = Vec::new();
            for c in u.attached.iter().rev() {
                if !seen.contains(&c.def) {
                    seen.push(c.def);
                    out.push(Opt::Card(c.handle));
                }
            }
        }
    }
    out
}

/// How many resource cards player `p` has on the field: the attach pool and the cards attached to their units.
pub(crate) fn resources_on_field(ctx: &Ctx, p: usize) -> usize {
    let rs = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return 0 };
    ctx.players[p].zones[*pool].len() + ctx.players[p].zones.iter().flatten().map(|c| c.attached.len()).sum::<usize>()
}

/// The phase bit of an ordered move's `sub` once its cards have moved: bits 0-7 the controller's cards moved, 8-15 the other
/// player's, 16-21 and 22-27 how many of each are still to be ordered (at most 63, the picks of a move are at most 60).
pub(crate) const ORDER_PHASE: u32 = 1 << 30;

/// The phase bit of an ordered move's `sub` while its picks are over and the moved cards are still to be counted (bits 6-15 and
/// 16-25 keep the two libraries' lengths at the start, plus 1 for the controller's so that the start is never 0).
pub(crate) const COUNT_PHASE: u32 = 1 << 29;

/// The `sub` that starts an ordered move: the lengths of the controller's and the other player's libraries.
pub(crate) fn order_start(me: usize, opp: usize) -> u32 {
    ((me.min(1022) as u32 + 1) << 6) | ((opp.min(1023) as u32) << 16)
}

/// The library lengths an ordered move's `sub` remembers (controller's, other player's).
pub(crate) fn order_lengths(sub: u32) -> (u32, u32) {
    (((sub >> 6) & 0x3FF).saturating_sub(1), (sub >> 16) & 0x3FF)
}

/// How many cards a selecting block has picked so far (an ordered move keeps the count in the low bits of `sub`).
pub(crate) fn pick_count(block: &Block, sub: u32) -> u32 {
    match block {
        Block::Move { order: true, .. } => sub & 0x3F,
        Block::Give { any_state: true, .. } => sub & !GIVE_ASKED,
        _ => sub,
    }
}

/// The `sub` bit of a `give-resource` block with `any_state` once the number of active cards was chosen (kept in the effect's number).
pub(crate) const GIVE_ASKED: u32 = 1 << 26;
pub(crate) const GIVE_AMOUNT: u32 = 1 << 27;
pub(crate) const GIVE_SPLIT: u32 = 1 << 25;
pub(crate) const GIVE_PICK: u32 = 1 << 24;
pub(crate) const GIVE_TOTAL: u32 = 1023 << 6;

pub(crate) fn give_rested_options(ctx: &Ctx, task: &EffectTask, block: &Block) -> Vec<Opt> {
    let Block::Give { count, up_to: true, rested_only: true, .. } = block else { return vec![] };
    let left = (task.sub & GIVE_TOTAL) >> 6;
    if task.sub & GIVE_PICK == 0 || left == 0 || left > *count {
        return vec![];
    }
    let Some((owner, zone, index)) = task.chosen.and_then(|handle| ctx.find(handle)) else { return vec![] };
    let rules = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, max_per_unit, .. }) = rules.attach.map(|index| &rules.actions[index]) else { return vec![] };
    if (zone != rules.roles.board && Some(zone) != rules.roles.primary_unit)
        || ctx.players[owner].zones[zone][index].attached.len() >= *max_per_unit as usize {
        return vec![];
    }
    ctx.players[owner].zones[*pool].iter().filter(|card| card.rested).map(|card| Opt::Card(card.handle)).collect()
}

pub(crate) fn give_amount_options(ctx: &Ctx, task: &EffectTask, block: &Block) -> Vec<Opt> {
    let Block::Give { count, active_only, rested_only, up_to: true, .. } = block else { return vec![] };
    if task.sub & GIVE_AMOUNT == 0 {
        return vec![];
    }
    let Some((owner, zone, pos)) = task.chosen.and_then(|handle| ctx.find(handle)) else { return vec![Opt::Mode(0)] };
    let rules = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, max_per_unit, .. }) = rules.attach.map(|index| &rules.actions[index]) else { return vec![] };
    let (active, rested) = ctx.players[owner].zones[*pool].iter().fold((0, 0), |(active, rested), card| {
        if card.rested { (active, rested + 1) } else { (active + 1, rested) }
    });
    let space = (*max_per_unit as usize).saturating_sub(ctx.players[owner].zones[zone][pos].attached.len());
    let available = (if *rested_only { 0 } else { active }) + (if *active_only { 0 } else { rested });
    let upper = (*count as usize).min(space).min(available);
    if task.sub & GIVE_SPLIT == 0 {
        return (0..=upper).map(Opt::Mode).collect();
    }
    let total = ((task.sub & GIVE_TOTAL) >> 6) as usize;
    if total == 0 || total > upper {
        return vec![];
    }
    (total.saturating_sub(rested)..=total.min(active)).map(Opt::Mode).collect()
}

/// A give with an owner chosen during the effect, or a one-card rested-resource cost on the opponent.
pub(crate) fn give_from_pool_choice(block: &Block, cost: bool) -> bool {
    matches!(block, Block::Give { sel, count: 1, rested_only, .. }
        if if cost { sel.filter.side == Side::Opponent && *rested_only } else { sel.filter.side == Side::Any })
}

/// One representative per resource state. Resources with distinct statuses can have different future effects.
pub(crate) fn pool_give_options(ctx: &Ctx, block: &Block, unit: Option<Handle>) -> Vec<Opt> {
    let Block::Give { rested_only, active_only, .. } = block else { return Vec::new() };
    let Some((owner, _, _)) = unit.and_then(|h| ctx.find(h)) else { return Vec::new() };
    let rs = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return Vec::new() };
    let mut distinct = Vec::<&CardInst>::new();
    for c in &ctx.players[owner].zones[*pool] {
        if (*rested_only && !c.rested) || (*active_only && c.rested) {
            continue;
        }
        if !distinct.iter().any(|d| d.def == c.def && d.rested == c.rested && d.grants == c.grants && d.lasting_grants == c.lasting_grants
            && d.mods == c.mods && d.battle_mods == c.battle_mods && d.lasting_mods == c.lasting_mods && d.base_sets == c.base_sets) {
            distinct.push(c);
        }
    }
    distinct.into_iter().map(|c| Opt::Card(c.handle)).collect()
}

/// The numbers of active cards a `give-resource` block with `any_state` may give: `(lowest, highest)`, from the pool of the units
/// its selector reaches. `None` when no card can be given.
pub(crate) fn give_state_range(ctx: &Ctx, player: usize, block: &Block) -> Option<(usize, usize)> {
    let Block::Give { sel, count, .. } = block else { return None };
    let rs = &ctx.game.ruleset;
    let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) else { return None };
    let owner = match sel.filter.side {
        Side::SelfSide => player,
        Side::Opponent => *ctx.opponents(player).first()?,
        Side::Any => return None,
    };
    let (active, rested) = ctx.players[owner].zones[*pool].iter().fold((0usize, 0usize), |(a, r), c| if c.rested { (a, r + 1) } else { (a + 1, r) });
    let given = (*count as usize).min(active + rested);
    // nothing to ask when there is no card to give or no unit to give it to
    if given == 0 || ctx.candidates_for(player, sel, block, None).is_empty() {
        return None;
    }
    Some((given.saturating_sub(rested), given.min(active)))
}

/// `sub` after one more card of the controller (`mine`) or of the other player was put in order.
pub(crate) fn order_placed(sub: u32, mine: bool) -> u32 {
    if mine { sub - (1 << 16) } else { sub - (1 << 22) }
}

/// Who orders next in an ordered move and the cards they may put next at the very bottom (`None`: all are placed).
pub(crate) fn order_turn(ctx: &Ctx, controller: usize, sub: u32, top: bool) -> Option<(usize, Vec<Opt>)> {
    if sub & ORDER_PHASE == 0 {
        return None;
    }
    let (mine, theirs, mine_left, theirs_left) = (sub & 0xFF, (sub >> 8) & 0xFF, (sub >> 16) & 0x3F, (sub >> 22) & 0x3F);
    let (p, count, left) = if mine_left > 0 {
        (controller, mine, mine_left)
    } else if theirs_left > 0 {
        (*ctx.opponents(controller).first()?, theirs, theirs_left)
    } else {
        return None;
    };
    let options = if top {
        let lib = &ctx.players[p].zones[ctx.game.ruleset.roles.library];
        if left > count || count as usize > lib.len() {
            return None;
        }
        lib[(count - left) as usize..count as usize].iter().map(|c| Opt::Card(c.handle)).collect()
    } else {
        cost_order_options(ctx, p, count, left)
    };
    (options.len() == left as usize).then_some((p, options))
}

/// The cards a `peek` block shows its controller: the top cards of the library it names (none: nothing to show).
pub(crate) fn peek_options(ctx: &Ctx, player: usize, block: &Block) -> Vec<Opt> {
    let Block::Peek { count, theirs } = block else { return Vec::new() };
    let p = if *theirs { ctx.opponents(player).first().copied() } else { Some(player) };
    let Some(p) = p else { return Vec::new() };
    ctx.players[p].zones[ctx.game.ruleset.roles.library].iter().take(*count as usize).map(|c| Opt::Card(c.handle)).collect()
}

/// Is the nearest pending attack in `stack` aimed at a unit matching `f` (sides seen from `player`), as it is now?
pub(crate) fn attack_target_matches(ctx: &Ctx, stack: &[Task], player: usize, f: &Filter) -> bool {
    crate::cov::hit("cond-attack-target");
    let Some(Task::Battle { target: TargetRef::Unit(h), .. }) = stack.iter().rev().find(|t| matches!(t, Task::Battle { .. })) else { return false };
    ctx.find(*h).is_some_and(|(o, z, i)| ctx.side_ok(player, o, f.side) && f.has_zone(z) && ctx.matches(o, z, &ctx.players[o].zones[z][i], f))
}

/// Do the conditions of a `check`, an `if` or a `may` hold for the effect task `t` ("that card", the chosen number and the pending
/// attack in `stack` included)? Shared by the engine and the save loader, which must offer exactly the questions the engine asks.
pub(crate) fn effect_conditions_hold(ctx: &Ctx, stack: &[Task], t: &EffectTask, conditions: &[Cond]) -> bool {
    let game = ctx.game;
    // on the field "that card" is read as it is now (its power, its state); elsewhere by its printed data
    let that = |f: &Filter| {
        t.chosen.and_then(|h| ctx.find(h)).is_some_and(|(o, z, i)| {
            let inst = &ctx.players[o].zones[z][i];
            if ctx.is_unit_zone(z) {
                f.kind_ok(game.cards[inst.def].kind) && ctx.matches_with_any_zone(o, z, inst, f)
            } else {
                f.matches_def(game, inst.def)
            }
        })
    };
    // "the revealed card has the chosen cost": its printed value (it lies in a deck, where no effect applies)
    let that_number = |stat: usize| {
        t.number.is_some_and(|v| t.chosen.and_then(|h| ctx.find(h)).is_some_and(|(o, z, i)| game.cards[ctx.players[o].zones[z][i].def].stats.get(stat).copied() == Some(v)))
    };
    conditions.iter().all(|c| match c {
        Cond::ThatCard(f) => that(f),
        Cond::ThatCardNumber { stat } => that_number(*stat),
        Cond::ThatCardInPlay => t.chosen.and_then(|h| ctx.find(h)).is_some_and(|(_, z, _)| ctx.is_unit_zone(z)),
        Cond::ThatCardGone => t.chosen.is_some() && !t.chosen.and_then(|h| ctx.find(h)).is_some_and(|(_, z, _)| ctx.is_unit_zone(z)),
        Cond::ThatCardInZone { zone } => t.chosen.and_then(|handle| ctx.find(handle)).is_some_and(|(_, current, _)| current == *zone),
        Cond::AttackTarget(f) => attack_target_matches(ctx, stack, t.player, f),
        _ => ctx.fresh().with_number(t.number).with_chosen(t.chosen).cond_holds(t.player, Some(t.source), c),
    })
}
