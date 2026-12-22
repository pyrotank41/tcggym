//! Loading and validating packs. A pack is plain JSON data; nothing in it can run code.
//! Unknown or malformed data is rejected with an error naming the file and the field.
//! The one exception is an effect building block (or condition) the engine does not
//! have: that is not an error, it marks the card `needs-block`.

use crate::error::PackError;
use crate::catalog::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const MANIFEST_FILE: &str = "manifest.json";
pub const RULESET_FILE: &str = "ruleset/ruleset.json";
pub const SUPPORTED_FORMAT: u32 = 0;
/// Largest absolute value accepted for any stat, amount, counter bound or threshold.
/// Keeps arithmetic far from `i64` overflow (the engine also saturates as a second guard).
/// Largest deck size and copy limit a ruleset may declare (keeps deck checking cheap).
pub const MAX_DECK_SIZE: u32 = 1000;
pub const MAX_DECK_COPIES: u32 = 1000;
pub const MAX_ABS_VALUE: i64 = 1_000_000_000;
/// Largest `limit` a redirect option may declare.
pub const MAX_REDIRECTS: u32 = 8;

// ---------------------------------------------------------------- raw (file) shapes

#[path = "legacy_online_rooms.rs"]
mod legacy_online_rooms;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    #[serde(default, deserialize_with = "capability")]
    online_rooms: Option<bool>,
    #[serde(default, deserialize_with = "capability")]
    life_tiebreaks: Option<bool>,
    #[serde(default)]
    min_engine: Option<String>,
    game: String,
    format: u32,
    pack_id: String,
    pack_version: String,
    ruleset_version: String,
    rules_source: String,
    license: String,
    #[serde(default = "default_art")]
    art: String,
    /// The name the interface shows for the game (optional; without it the interface shows the game id).
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    unofficial: bool,
}
// An explicit false overrides a legacy declaration. Reject null and non-booleans.
fn capability<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}

impl RawManifest {
    fn declared(&self, value: Option<bool>) -> bool {
        value.unwrap_or_else(|| {
            // An attached card list does not change the rules release.
            let rules = self.pack_version.split('+').next().unwrap_or_default();
            legacy_online_rooms::RELEASES.contains(&(self.game.as_str(), self.pack_id.as_str(), rules))
        })
    }
}

/// Longest `title` of a manifest, in characters.
pub const MAX_TITLE_CHARS: usize = 80;
/// Exclude display metadata from the gameplay fingerprint. Preserve the original
/// byte-for-byte path for older manifests without either display field.
fn manifest_for_hash(text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Object(mut m)) if m.contains_key("title") || m.contains_key("unofficial") => {
            m.remove("title");
            m.remove("unofficial");
            serde_json::Value::Object(m).to_string()
        }
        _ => text.to_string(),
    }
}
fn default_art() -> String {
    "own-faces".to_string()
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawVisibility {
    Owner,
    Public,
    Hidden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawZone {
    name: String,
    #[serde(default)]
    capacity: Option<u32>,
    visibility: RawVisibility,
    #[serde(default)]
    ordered: bool,
    #[serde(default)]
    restable: bool,
    #[serde(default)]
    damage_zone: Option<RawDamageZone>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDamageZone {
    to: String,
    #[serde(default)]
    triggers: bool,
    #[serde(default)]
    check_in: Option<String>,
    #[serde(default)]
    reveal_to: Option<String>,
    #[serde(default)]
    finish_to: Option<String>,
    #[serde(default)]
    face_up_open: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCounter {
    name: String,
    #[serde(default)]
    initial: i64,
    #[serde(default)]
    min: i64,
    #[serde(default)]
    max: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStat {
    name: String,
    /// Lowest value a card may carry for this stat, and the floor for its effective value.
    #[serde(default)]
    min: i64,
    #[serde(default)]
    highest: bool,
    #[serde(default)]
    fixed_zero: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoles {
    library: String,
    hand: String,
    trash: String,
    board: String,
    #[serde(default, alias = "leader")]
    primary_unit: Option<String>,
    #[serde(default, alias = "resources")]
    resource_deck: Option<String>,
    #[serde(default, alias = "stage")]
    support_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKind {
    name: String,
    play_to: String,
    #[serde(default)]
    enters_rested: bool,
    #[serde(default)]
    start_zone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeckRules {
    min_size: u32,
    max_size: u32,
    max_copies: u32,
    #[serde(default)]
    kind_limits: Vec<RawKindLimit>,
    #[serde(default, alias = "colors_match_leader")]
    colors_match_primary_unit: bool,
    #[serde(default)]
    copies_by_name: bool,
    #[serde(default)]
    banned: Vec<String>,
    /// The format checked when a deck file names none.
    #[serde(default)]
    default_format: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKindLimit {
    kind: String,
    #[serde(default)]
    min: u32,
    max: u32,
    #[serde(default)]
    max_copies: Option<u32>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawMeaning {
    Haste,
    Unblockable,
    DoubleHit,
    #[serde(alias = "banish")]
    DiscardDamageCards,
    CannotAttack,
    CannotBlock,
    CannotBeDestroyedInBattle,
    CannotBeDestroyedByEffects,
    CannotBeTargeted,
    HasteUnits,
    AttackAnyUnit,
    /// A keyword with no rule of its own: only filters (and the interface) look at it.
    Keyword,
    SkipRefresh,
    CannotBeDestroyedByOpponentEffects,
    CannotLeaveByOpponentEffects,
    CannotBeRested,
    CannotBeRestedByOpponentEffects,
    EffectsNegated,
    NoPlayByEffect,
    Attribute,
    AttackCost,
    AttackCostDiscard,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFlag {
    name: String,
    meaning: RawMeaning,
    /// With meaning `attribute`: the attribute the flag gives.
    #[serde(default)]
    attribute: Option<String>,
    /// With meaning `attack-cost-discard`: how many hand cards each attack costs (1 to 10).
    #[serde(default)]
    amount: Option<u32>,
    #[serde(default)]
    cost: Option<RawCost>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSeatSel {
    Seat(usize),
    Named(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTurnRule {
    seat: RawSeatSel,
    #[serde(default)]
    turn: u32,
    #[serde(default)]
    no_draw: bool,
    #[serde(default)]
    no_attack: bool,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawDeckLists {
    Public,
    Secret,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawScope {
    All,
    Active,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawTie {
    DestroyBoth,
    DestroyNone,
    AttackerSurvives,
    DefenderSurvives,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBattle {
    #[serde(default)]
    on_tie: Option<RawTie>,
    #[serde(default)]
    attacker_destroyable: Option<bool>,
    #[serde(default)]
    destroys: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawCount {
    One(u32),
    PerSeat(Vec<u32>),
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawOpponents {
    AllOthers,
    NextSeat,
}

fn default_players() -> u32 {
    2
}

#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "kebab-case", deny_unknown_fields)]
enum RawStep {
    Shuffle { zone: String },
    Draw {
        from: String,
        to: String,
        count: RawCount,
        #[serde(default)]
        schedule: Vec<RawSched>,
        #[serde(default)]
        cap: Option<u32>,
    },
    FillDamage { #[serde(default)] stat: Option<String>, #[serde(default)] count: Option<u32> },
    Unrest { zone: String },
    AddCounter { counter: String, amount: i64 },
    CopyCounter { from: String, to: String },
    ExpireBonuses,
    ReturnAttached {
        #[serde(default)]
        scope: Option<RawScope>,
    },
    FirstPlayer { mode: RawFirstMode, #[serde(default)] seat: Option<usize> },
    Mulligan,
    StartEffects,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSched {
    seat: RawSeatSel,
    #[serde(default)]
    turn: u32,
    count: u32,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawFirstMode {
    Flip,
    FlipChoice,
    Choice,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawTriggerOrder {
    Fixed,
    Choose,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPhase {
    name: String,
    #[serde(default)]
    auto: Vec<RawStep>,
    #[serde(default)]
    allow: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum RawAction {
    Play {
        name: String,
        from: String,
        #[serde(default)]
        pay: Option<String>,
        #[serde(default)]
        pay_rest: Option<String>,
        cost_stat: String,
    },
    Attack {
        name: String,
        stat: String,
        #[serde(default)]
        target_counter: Option<String>,
        #[serde(default)]
        player_damage: Option<u32>,
        #[serde(default)]
        player_defence: Option<i64>,
        #[serde(default)]
        target_filter: Option<RawFilter>,
        #[serde(default)]
        attacker_filter: Option<RawFilter>,
        #[serde(default)]
        target_player: Option<bool>,
        #[serde(default, alias = "target_leader")]
        target_primary_unit: Option<bool>,
        #[serde(default)]
        fresh_units_wait: Option<bool>,
        #[serde(default)]
        battle: Option<RawBattle>,
    },
    Attach {
        name: String,
        pool: String,
        stat: String,
        bonus: i64,
        max_per_unit: u32,
        #[serde(default)]
        owner_turn_only: bool,
        #[serde(default)]
        from_ready: bool,
        #[serde(default)]
        returns_rested: bool,
    },
    Activate { name: String },
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawResponders {
    Opponents,
    Defender,
    Actor,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWindow {
    name: String,
    /// Name of the action after which the window opens (not for a nested window).
    #[serde(default)]
    after: Option<String>,
    /// A nested window: opens when a response card is played in the window of this name.
    #[serde(default)]
    after_response_in: Option<String>,
    #[serde(default)]
    nest_limit: Option<u32>,
    #[serde(default)]
    skip_if_unblockable: bool,
    #[serde(default)]
    finish_if_battle_interrupted: bool,
    /// The window closes as soon as its redirect is used once (a single block per battle).
    #[serde(default)]
    close_after_redirect: bool,
    /// Nobody is asked when the only option is Pass (needs a window no card responds in, with no counter rule).
    #[serde(default)]
    skip_if_only_pass: bool,
    responders: RawResponders,
    from: String,
    #[serde(default)]
    pay: Option<String>,
    #[serde(default)]
    pay_rest: Option<String>,
    cost_stat: String,
    #[serde(default)]
    redirect: Option<RawRedirect>,
    #[serde(default)]
    counter: Option<RawDiscardCounter>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRedirect {
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    allow_current_board_target: bool,
    #[serde(default)]
    rest: bool,
    /// Most redirects per action (default 1, at most `MAX_REDIRECTS`).
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDiscardCounter {
    from: String,
    to: String,
    stat: String,
    #[serde(default)]
    second_stat: Option<String>,
    #[serde(default)]
    unit_recipients: bool,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawSide {
    #[serde(rename = "self")]
    SelfSide,
    Opponent,
    Any,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawChooser {
    #[serde(rename = "self")]
    SelfPlayer,
    Opponent,
    Random,
    All,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCountCmp {
    op: RawOp,
    value: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStatCmp {
    stat: String,
    op: RawOp,
    /// A fixed number, or (instead) `amount`: a number read from the position.
    #[serde(default)]
    value: Option<i64>,
    #[serde(default)]
    amount: Option<Value>,
}

/// Any-of / all-of / not on a set of words.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawTags {
    #[serde(default)]
    any: Vec<String>,
    #[serde(default)]
    all: Vec<String>,
    #[serde(default)]
    not: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFilter {
    #[serde(default)]
    side: Option<RawSide>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    zone: Option<String>,
    /// Several zones (instead of `zone`).
    #[serde(default)]
    zones: Vec<String>,
    #[serde(default)]
    stats: Vec<RawStatCmp>,
    #[serde(default)]
    rested: Option<bool>,
    #[serde(default)]
    attached: Option<bool>,
    /// The number of attached cards compared with a number (at least one is required: `>=`/`==`/`>` with a value of 1 or more).
    #[serde(default)]
    attached_count: Option<RawCountCmp>,
    /// The card lies face up (`true`) or face down (`false`) in a damage zone.
    #[serde(default)]
    face_up: Option<bool>,
    #[serde(default)]
    traits: Option<RawTags>,
    #[serde(default)]
    colors: Option<RawTags>,
    #[serde(default)]
    names: Option<RawTags>,
    #[serde(default)]
    attributes: Option<RawTags>,
    #[serde(default)]
    flags: Option<RawTags>,
    /// The card's name contains any of these words (ASCII case ignored).
    #[serde(default)]
    name_contains: Vec<String>,
    /// Any of the card's types contains any of these words (ASCII case ignored).
    #[serde(default)]
    trait_contains: Vec<String>,
    /// None of the card's types contains any of these words ("that do not have a type including X").
    #[serde(default)]
    no_trait_contains: Vec<String>,
    /// "Other than this card": the effect's own card is not a candidate (selectors, `count` conditions and continuous effects only).
    #[serde(default)]
    other_than_source: bool,
    /// Only the effect's own card can match ("this card"; selectors and conditions only).
    #[serde(default)]
    only_source: bool,
    /// Several kinds (instead of `kind`): the card is of any of them.
    #[serde(default)]
    kinds: Vec<String>,
    /// Comparisons of printed ("base") stat values.
    #[serde(default)]
    base_stats: Vec<RawStatCmp>,
    /// The card has an effect with each of these triggers / with none of these.
    #[serde(default)]
    has_trigger: Vec<String>,
    #[serde(default)]
    lacks_trigger: Vec<String>,
    /// The card has two or more colours (`true`) or at most one (`false`).
    #[serde(default)]
    multicolored: Option<bool>,
    /// The card has no text (`true`) or has some (`false`).
    #[serde(default)]
    no_text: Option<bool>,
    /// Alternatives: the card must also match one of these filters (each with its own zones; without zones, the main filter's).
    #[serde(default)]
    either: Vec<RawFilter>,
    /// A test against the card the effect remembers ("that card").
    #[serde(default)]
    that_card: Option<RawThatRel>,
    /// The card's current stat compared with the number of cards attached to it.
    #[serde(default)]
    attached_vs: Vec<RawAttachedVs>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawThatRel {
    #[serde(default)]
    same_name: bool,
    #[serde(default)]
    other_colors: bool,
    #[serde(default)]
    not: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAttachedVs {
    stat: String,
    op: RawOp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPick {
    #[serde(default)]
    min: u32,
    max: u32,
    /// Remember how many picked cards the block acted on, as the effect's number.
    #[serde(default)]
    count: bool,
    /// Each pick has a card name no earlier pick of the selection has.
    #[serde(default)]
    distinct_names: bool,
    /// Each pick is of a card kind no earlier pick of the selection is of.
    #[serde(default)]
    distinct_kinds: bool,
    /// The picked cards' values of a stat add up to at most `max`.
    #[serde(default)]
    total: Option<RawPickTotal>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPickTotal {
    stat: String,
    max: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLoss {
    counter: String,
    at_or_below: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTurnLimit {
    turns: u32,
    #[serde(default)]
    tiebreak_counter: Option<String>,
    #[serde(default)]
    tiebreak_zone: Option<String>,
}

/// Default step budget of one action.
pub(crate) const DEFAULT_MAX_EFFECT_STEPS: u32 = 10_000;

/// `lose` is the old spelling of `on-draw`.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RawDeckOut {
    Lose,
    OnDraw,
    OnEmpty,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
enum RawLastDamage {
    #[default]
    Lose,
    SurviveOnLast,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEnd {
    loss: Vec<RawLoss>,
    deck_out: RawDeckOut,
    #[serde(default)]
    last_damage: RawLastDamage,
    turn_limit: RawTurnLimit,
    /// Step budget of one action (see `Ruleset::max_effect_steps`); default 10000.
    #[serde(default)]
    max_effect_steps: Option<u32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawDamageBatching {
    Named(DamageBatching),
    Legacy(bool),
}

impl Default for RawDamageBatching {
    fn default() -> Self {
        Self::Named(DamageBatching::default())
    }
}

impl From<RawDamageBatching> for DamageBatching {
    fn from(value: RawDamageBatching) -> Self {
        match value {
            RawDamageBatching::Named(mode) => mode,
            RawDamageBatching::Legacy(false) => Self::AllAtOnce,
            RawDamageBatching::Legacy(true) => Self::PerPoint,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRuleset {
    id: String,
    version: String,
    #[serde(default = "default_players")]
    players: u32,
    #[serde(default)]
    opponents: Option<RawOpponents>,
    stats: Vec<RawStat>,
    max_actions_per_turn: u32,
    zones: Vec<RawZone>,
    counters: Vec<RawCounter>,
    roles: RawRoles,
    kinds: Vec<RawKind>,
    deck_rules: RawDeckRules,
    setup: Vec<RawStep>,
    phases: Vec<RawPhase>,
    actions: Vec<RawAction>,
    #[serde(default)]
    windows: Vec<RawWindow>,
    #[serde(default)]
    trigger_order: Option<RawTriggerOrder>,
    #[serde(default)]
    fixed_point_conditions: bool,
    #[serde(default)]
    order_phase_expiries: bool,
    #[serde(default)]
    shuffle_start_effect_decks: bool,
    /// `fixed` (default) or `turn-player-first`.
    #[serde(default)]
    trigger_priority: Option<String>,
    #[serde(default)]
    flags: Vec<RawFlag>,
    #[serde(default)]
    turn_rules: Vec<RawTurnRule>,
    #[serde(default)]
    deck_lists: Option<RawDeckLists>,
    #[serde(default)]
    replace_on_play: Option<String>,
    /// The zones with a capacity the replace rule covers (default: the board only).
    #[serde(default)]
    replace_zones: Vec<String>,
    /// Replacing a unit is rule processing: no leave trigger fires for the sent-away unit.
    #[serde(default)]
    replace_silent: bool,
    #[serde(default)]
    select_protected: bool,
    #[serde(default)]
    select_before_resolving: bool,
    /// A card an effect moves between two secret zones is revealed (rule 11-2-1): it lies face up in its new zone.
    #[serde(default)]
    reveal_secret_moves: bool,
    #[serde(default)]
    reveal_ordered_hand_moves: bool,
    /// Revealed cards turn face down again when the effect that revealed them has finished (rule 11-2-2).
    #[serde(default)]
    reveal_ends_with_effect: bool,
    #[serde(default)]
    scoped_reveals: bool,
    #[serde(default)]
    reveal_ends_with_cost: bool,
    #[serde(default)]
    self_move_trigger_public_destination: bool,
    /// Default true: an "exactly N" pick from a hidden zone may be answered with "none".
    #[serde(default)]
    may_choose_none_from_hidden: Option<bool>,
    /// Triggers set off while an effect resolves wait until it has resolved (rules 8-6-3, 8-6-1-1).
    #[serde(default)]
    wait_for_effect: bool,
    /// A battle's damage-step effects resolve before it ends, then its end-of-battle effects, then battle-long effects end
    /// (rules 7-1-4, 7-1-5, 8-6-2).
    #[serde(default, alias = "battle_end_steps")]
    resolve_battle_in_steps: bool,
    /// Damage is dealt one point at a time, each taken card's question handled before the next (rules 4-6-2-2, 8-6-2-1).
    #[serde(default, alias = "damage_one_at_a_time")]
    damage_batching: RawDamageBatching,
    #[serde(default)]
    dealer_reactions_before_taken: bool,
    end: RawEnd,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEffect {
    trigger: String,
    #[serde(default)]
    invoked_timing: Option<String>,
    #[serde(default)]
    window: Option<String>,
    #[serde(default)]
    conditions: Vec<Value>,
    #[serde(default)]
    cost: Option<RawCost>,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    once_per_turn: Option<RawOnce>,
    /// Effects of the card with the same group share one once-per-turn limit (two events of one effect).
    #[serde(default)]
    once_group: Option<String>,
    #[serde(default)]
    when: Option<RawFilter>,
    /// Whose effect must have caused the event: `self`, `opponent` or `effect` (anyone's).
    #[serde(default)]
    by: Option<String>,
    /// The card whose effect caused the event (printed tests).
    #[serde(default)]
    by_card: Option<RawFilter>,
    #[serde(default)]
    exclude_taken_cause: bool,
    /// `on-resources-returned`: at least this many cards returned at once.
    #[serde(default)]
    min_count: Option<u32>,
    /// `on-card-played`: only a card played from this zone.
    #[serde(default)]
    from: Option<String>,
    /// `on-life-left`: only a card that went to this zone.
    #[serde(default)]
    to: Option<String>,
    /// A card picked, trashed or revealed while paying the cost becomes "that card" for the actions.
    #[serde(default)]
    remember_cost: bool,
    /// A replacement effect that is applied without asking (no "you may", open question 66).
    #[serde(default)]
    required: bool,
    /// A replacement effect's second event: `{"trigger": "instead-of-leave", "by": "opponent"}` (one effect, one question, one limit).
    #[serde(default)]
    or: Option<RawOrEvent>,
    actions: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOrEvent {
    trigger: String,
    #[serde(default)]
    by: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawOnce {
    Card,
    Name,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCost {
    #[serde(default)]
    counter: Option<String>,
    #[serde(default)]
    rest: Option<String>,
    #[serde(default)]
    amount: Option<i64>,
    /// Discard cards of your hand: `{"count": 1, "filter": {...}}`.
    #[serde(default)]
    discard: Option<RawDiscardCost>,
    /// Tire the effect's own card.
    #[serde(default)]
    tire_self: bool,
    /// Return this many of the cards attached to the effect's own card to the resource deck.
    #[serde(default)]
    return_attached: Option<i64>,
    /// Return this many resource cards from your pool and units to the resource deck ("a resource-return cost").
    #[serde(default)]
    return_resources: Option<i64>,
    /// Move the effect's own card from the field to a zone: `{"to": "trash"}`, `{"to": "deck"}` (the end), `{"to": "hand"}`.
    #[serde(default)]
    move_self: Option<RawMoveSelfCost>,
    /// Choose own cards and apply a block to each, in the listed order (after every part that asks nothing).
    #[serde(default)]
    choose: Vec<Value>,
    /// Move cards from the damage zone: `{"count": 1, "from": "top" | "bottom" | "top-or-bottom", "to": "hand"}`.
    #[serde(default, alias = "life")]
    buffer_cards: Option<RawBufferCost>,
    /// Trash this many cards from the top of the library.
    #[serde(default)]
    mill: Option<u32>,
    /// Return this many untired cards of the attach pool to the resource deck.
    #[serde(default)]
    return_active_resources: Option<i64>,
    /// Turn cards at an end of the damage zone face up or down: `{"count": 1, "face_up": true}` (the top cards), with
    /// `"from": "bottom"` the bottom cards, with `"from": "top-or-bottom"` the top or the bottom card, the player's choice (count 1).
    #[serde(default, alias = "turn_life")]
    turn_buffer: Option<RawTurnBufferCost>,
    /// Return resource cards of your field to the resource deck, each chosen: `{"count": 1}`, `{"count": 1, "or_more": true}`.
    #[serde(default)]
    return_chosen: Option<RawReturnChosenCost>,
    /// Alternatives ("trash X or Y"): the player pays exactly one of them, each written as a cost of one part.
    #[serde(default)]
    either: Vec<RawCost>,
    /// Return this many cards given to your units to the attach pool, rested, each chosen.
    #[serde(default)]
    detach_chosen: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReturnChosenCost {
    count: u32,
    #[serde(default)]
    or_more: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTurnBufferCost {
    count: u32,
    face_up: bool,
    #[serde(default)]
    from: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMoveSelfCost {
    to: String,
    #[serde(default)]
    top: bool,
    /// The card must match this as it is now (its current values: "this Character with a cost of 20 or more").
    #[serde(default)]
    test: Option<RawFilter>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBufferCost {
    #[serde(default = "one")]
    count: u32,
    #[serde(default)]
    from: Option<String>,
    to: String,
    /// Every card of the damage zone (leave out `count` and `from`).
    #[serde(default)]
    all: bool,
    #[serde(default)]
    nonempty: bool,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDiscardCost {
    count: u32,
    #[serde(default)]
    filter: Option<RawFilter>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContinuous {
    #[serde(default)]
    conditions: Vec<Value>,
    #[serde(default)]
    after_continuous: bool,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    stat: Option<String>,
    #[serde(default)]
    amount: Option<i64>,
    #[serde(default)]
    flag: Option<String>,
    /// A cost change (negative: a reduction) for cards that match the filter, in any zone (a hand, say), applied
    /// to the cost stat of the ruleset's first play action whenever one of them is played.
    #[serde(default)]
    cost: Option<i64>,
    /// The effect works while this card is in its owner's hand and changes this card's own `cost` (no filter).
    #[serde(default)]
    in_hand: bool,
    /// The stat `amount` is multiplied by a count: `{"by": amount, "every": n}`.
    #[serde(default)]
    scale: Option<RawScale>,
    /// A protection only against cards that match this filter (the opposing card in battle, or the card whose effect acts).
    #[serde(default)]
    vs: Option<RawFilter>,
    /// The base value of a stat becomes `value` (or the controller's leader's base value with `copy: "own-leader"`).
    #[serde(default)]
    set_base: Option<RawSetBase>,
    /// The units reached may attack only cards matching this filter.
    #[serde(default)]
    attack_only: Option<RawFilter>,
    #[serde(default)]
    attack_alternative: Option<(String, u8)>,
    /// The units reached may not attack cards matching this filter.
    #[serde(default)]
    attack_not: Option<RawFilter>,
    /// Cards of the controller matching this filter (printed data) are played rested.
    #[serde(default)]
    play_rested: Option<RawFilter>,
    /// The effect negates: `"all"` (every effect of the units the `filter` reaches) or `{"triggers": [...]}` (the controller's effects
    /// with those triggers).
    #[serde(default)]
    negate: Option<RawNegate>,
    /// One resource card placed in the controller's phase is given to this card (a Leader).
    #[serde(default)]
    place_given: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
enum RawNegate {
    All,
    Triggers(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSetBase {
    stat: String,
    #[serde(default)]
    value: Option<i64>,
    #[serde(default)]
    copy: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVerified {
    ruleset_version: String,
    date: String,
    #[serde(default)]
    tests: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCard {
    block: Option<String>,
    id: String,
    name: String,
    kind: String,
    #[serde(default)]
    stats: BTreeMap<String, i64>,
    #[serde(default)]
    colors: Vec<String>,
    #[serde(default)]
    traits: Vec<String>,
    #[serde(default)]
    rarity: Option<String>,
    #[serde(default)]
    attribute: Option<String>,
    /// Several attributes (a card may have more than one); `attribute` is shorthand for one.
    #[serde(default)]
    attributes: Vec<String>,
    #[serde(default)]
    effects: Vec<RawEffect>,
    #[serde(default)]
    continuous: Vec<RawContinuous>,
    #[serde(default)]
    flags: Vec<String>,
    /// Names the card is also treated as having (in every zone, by its own text).
    #[serde(default)]
    also_names: Vec<String>,
    /// A deck may hold any number of this card (its own deck-construction text).
    #[serde(default)]
    any_copies: bool,
    /// The card's own changes to the rules of the game, as a deck's leader.
    #[serde(default)]
    rules: Option<RawCardRules>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    verified: Option<RawVerified>,
    /// `preview`: officially shown but not yet on the official card list. Absent for released cards.
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCardRules {
    #[serde(default)]
    deck_only: Option<RawFilter>,
    #[serde(default)]
    deck_not: Vec<RawFilter>,
    #[serde(default)]
    kind_counts: BTreeMap<String, u32>,
    /// `win` or `end-of-turn`.
    #[serde(default)]
    deck_out: Option<String>,
    /// `deck-bottom`: a face-up Life card taken as damage goes to the bottom of the deck instead of the hand.
    #[serde(default, alias = "face_up_life")]
    face_up_buffer: Option<String>,
    #[serde(default)]
    mirror_uses_turn_order: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeckEntry {
    id: String,
    count: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDeck {
    id: String,
    name: String,
    /// The format file (`formats/<id>.json`) the deck is checked against.
    #[serde(default)]
    format: Option<String>,
    cards: Vec<RawDeckEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRestricted {
    id: String,
    max: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDatedBan {
    id: String,
    from: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBannedPair {
    cards: [String; 2],
    from: String,
}

/// A format file: a dated list of banned and restricted cards.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFormat {
    name: Option<String>,
    legal_blocks: Option<Vec<String>>,
    #[serde(default)]
    rotated_on: BTreeMap<String, String>,
    /// A separately distributed card list can be a subset of a published format.
    #[serde(default)]
    partial_catalog: bool,
    /// Preview cards (status `preview`) may be in decks. Off for every official format.
    #[serde(default)]
    allow_preview: bool,
    id: String,
    version: String,
    #[serde(default)]
    banned: Vec<String>,
    #[serde(default)]
    effective_on: Option<String>,
    #[serde(default)]
    dated_bans: Vec<RawDatedBan>,
    #[serde(default)]
    banned_pairs: Vec<RawBannedPair>,
    #[serde(default)]
    restricted: Vec<RawRestricted>,
    /// The version of the published rules document the format (and ruleset) follow, for example `1.2.1`.
    #[serde(default)]
    rules_version: Option<String>,
    /// SHA-256 of that rules document (hex), so the pinned text can be checked.
    #[serde(default)]
    rules_sha256: Option<String>,
    /// An opt-in test format (an event variant still being checked): never a default, never ranked.
    #[serde(default)]
    beta: bool,
    /// Short notes for players about the format.
    #[serde(default)]
    notes: Vec<String>,
    /// Resource cards the format swaps into every deck.
    #[serde(default)]
    resource_variants: Vec<RawResourceVariant>,
}

/// A format's resource variant (see `ResourceVariant`): a card of its own, defined by the format.
#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct RawResourceVariant {
    id: String,
    name: String,
    /// The resource kind it belongs to (a kind that starts in the resource deck).
    kind: String,
    /// How many plain resource cards of that kind it replaces in each deck.
    #[serde(default = "one_copy")]
    copies: u32,
    /// The bonus it gives when attached, instead of the attach action's bonus.
    #[serde(default)]
    attach_bonus: Option<i64>,
    /// While it is in the resource deck, it is always the next card taken from there (it also starts on top).
    #[serde(default)]
    first: bool,
    #[serde(default)]
    text: String,
}

fn one_copy() -> u32 {
    1
}

fn is_format_date(date: &str) -> bool {
    let parts = date.as_bytes();
    if parts.len() != 10 || parts[4] != b'-' || parts[7] != b'-' || !parts.iter().enumerate().all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit()) {
        return false;
    }
    let year: u32 = date[..4].parse().unwrap();
    let month: usize = date[5..7].parse().unwrap();
    let day: u32 = date[8..].parse().unwrap();
    let february = if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 29 } else { 28 };
    let days = [0, 31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    year > 0 && day > 0 && days.get(month).is_some_and(|limit| day <= *limit)
}

// block / condition parameter shapes
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawWho {
    #[serde(rename = "self")]
    SelfPlayer,
    Opponent,
    EachPlayer,
    NextPlayer,
}
impl From<RawWho> for Who {
    fn from(w: RawWho) -> Who {
        match w {
            RawWho::SelfPlayer => Who::SelfPlayer,
            RawWho::Opponent => Who::Opponent,
            RawWho::EachPlayer => Who::EachPlayer,
            RawWho::NextPlayer => Who::NextPlayer,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDraw {
    #[serde(default)]
    count: u32,
    /// The count read from the position when the block starts (instead of `count`).
    #[serde(default)]
    amount: Option<Value>,
    #[serde(default)]
    who: Option<RawWho>,
    /// "Draw up to N": the player may stop before each card (rule 4-5-4).
    #[serde(default)]
    up_to: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PAddResources {
    count: u32,
    #[serde(default)]
    rested: bool,
    #[serde(default)]
    who: Option<RawWho>,
    #[serde(default)]
    up_to: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PMill {
    #[serde(default)]
    count: u32,
    /// The trashed card is remembered ("that card"): one card of your own deck.
    #[serde(default)]
    remember: bool,
    #[serde(default)]
    amount: Option<Value>,
    #[serde(default)]
    who: Option<RawWho>,
    #[serde(default)]
    up_to: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PArrangeBuffer {
    #[serde(default)]
    whose: Option<String>,
    #[serde(default)]
    to_deck: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PLookBuffer {
    whose: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PTakeBuffer {
    count: u32,
    /// `top` (default) or `bottom`.
    #[serde(default)]
    from: Option<String>,
    to: String,
    #[serde(default)]
    who: Option<RawWho>,
    #[serde(default)]
    up_to: bool,
    /// Stop when this many cards are left ("until you have 1 Life card").
    #[serde(default)]
    keep: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PShuffle {
    #[serde(default)]
    who: Option<RawWho>,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawMode {
    Choose,
    Random,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDiscard {
    #[serde(default)]
    count: u32,
    #[serde(default)]
    amount: Option<Value>,
    #[serde(default)]
    who: Option<RawWho>,
    #[serde(default)]
    mode: Option<RawMode>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PBlindHand {
    count: u32,
    #[serde(default)]
    self_owns: bool,
    #[serde(default)]
    discard: bool,
    #[serde(default)]
    reorder: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PKeep {
    keep: u32,
    #[serde(default)]
    who: Option<RawWho>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDamage {
    #[serde(default)]
    counter: Option<String>,
    amount: i64,
    #[serde(default)]
    who: Option<RawWho>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PRemove {
    /// `that-card`: K.O. the card an earlier step chose ("K.O. it").
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    require_success: bool,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PTurnFace {
    filter: RawFilter,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
    /// Turn the cards face up (`true`) or face down (`false`).
    face_up: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PMove {
    /// A filter picks the card; or `target: "self"` moves the effect's own card from the field.
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    target: Option<String>,
    to: String,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
    /// Put the card on top of the destination (default: the end of it).
    #[serde(default)]
    top: bool,
    /// The card lies face up in the destination (a damage zone only).
    #[serde(default)]
    face_up: bool,
    /// Several cards placed at the end of the library: each owner orders their own (rules 3-1-7, 3-1-8).
    #[serde(default)]
    order: bool,
    /// Remember the total number moved by an ordered batch.
    #[serde(default)]
    remember_count: bool,
    /// A hand-to-library move whose card identities are private.
    #[serde(default)]
    private: bool,
    /// Publish the identity at the time of placing the card face down.
    #[serde(default)]
    reveal: bool,
    /// With `target: "that-card"`: only from this zone (`deck`: the card still lies in your library).
    #[serde(default)]
    from: Option<String>,
    /// A second pick of an ordered move: `{"filter": ..., "chooser": ..., "pick": ...}`.
    #[serde(default)]
    also: Option<RawAlso>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAlso {
    filter: RawFilter,
    #[serde(default)]
    chooser: Option<RawChooser>,
    pick: RawPick,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSetRest {
    /// `"self"`: the effect's own card (a unit). Otherwise a filter picks the unit.
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PReveal {
    filter: RawFilter,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PRevealTop {
    count: u32,
    /// The effect remembers the revealed card ("that card"); `count` must be 1.
    #[serde(default)]
    remember: bool,
    /// Whose library: `self` (default) or `opponent`.
    #[serde(default)]
    whose: Option<String>,
    /// `life`: the top card of your damage zone instead of your library.
    #[serde(default)]
    from: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PRetarget {
    target: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PPeek {
    count: u32,
    #[serde(default)]
    whose: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PChooseNumber {
    min: i64,
    max: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondThatCardNumber {
    stat: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondThatCardZone {
    zone: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondThatCard {
    filter: RawFilter,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PInvoke {
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    taken: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PPlay {
    /// `"self"`: the effect's own card. Otherwise a `filter` picks the card.
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
    /// What it costs: `{"pay": N}` or `{"free": true}` (default free).
    #[serde(default)]
    cost: Option<RawPlayCost>,
    #[serde(default)]
    on_play: Option<bool>,
    /// The card enters tired ("play ... rested").
    #[serde(default)]
    rested: bool,
    /// Finish the whole selection before moving the chosen cards into play.
    #[serde(default)]
    together: bool,
    #[serde(default)]
    group_entries: bool,
    #[serde(default)]
    entry_group_start: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlayCost {
    #[serde(default)]
    pay: Option<i64>,
    #[serde(default)]
    free: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PGrant {
    flag: String,
    /// More flags given together with `flag` to the same card.
    #[serde(default)]
    also: Vec<String>,
    target: RawBonusTarget,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PReturnResources {
    #[serde(default)]
    count: u32,
    /// With `from: field`: return cards until the player has at most this number (an amount, read at each card) on their field.
    #[serde(default)]
    down_to: Option<Value>,
    from: String,
    /// With `from: field`: whose cards (`self` or `opponent`); that player chooses them.
    #[serde(default)]
    who: Option<RawWho>,
    /// With `from: field`: only active cards of the cost area may be returned.
    #[serde(default)]
    active_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PMoveGiven {
    count: u32,
    filter: RawFilter,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PGive {
    count: u32,
    #[serde(default)]
    up_to: bool,
    /// Only tired pool cards may be given (default true).
    #[serde(default)]
    rested_only: Option<bool>,
    /// Only untired pool cards may be given ("give 1 active DON!! card"; `rested_only` must then be left out or false).
    #[serde(default)]
    active_only: bool,
    /// Cards of either state may be given: the controller chooses how many are the active ones (`rested_only` and `active_only` must
    /// then be left out).
    #[serde(default)]
    any_state: bool,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PPlayerRule {
    rule: String,
    #[serde(default)]
    snapshot: bool,
    /// `replace`: how the card would leave the field (a replacement trigger name).
    #[serde(default)]
    instead_of: Option<String>,
    /// `replace`: how many hand cards are trashed instead.
    #[serde(default)]
    discard: Option<u32>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    who: Option<RawWho>,
    #[serde(default)]
    duration: Option<String>,
    /// `no-play`: only cards played from these zones (default: any zone).
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    allow_free_effects: bool,
    /// `no-ready-resources`: only effects of cards of this kind.
    #[serde(default)]
    by_kind: Option<String>,
    /// `next-play-cost`: how much the cost is lowered.
    #[serde(default)]
    amount: Option<i64>,
    /// `negate-triggers`: the triggers whose effects of the bound player's cards are negated.
    #[serde(default)]
    triggers: Vec<String>,
    /// `no-attack`: the cards that may not be attacked (the `filter` names the attackers).
    #[serde(default)]
    target: Option<RawFilter>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondThisTurn {
    event: String,
    filter: RawFilter,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSetResources {
    count: u32,
    #[serde(default)]
    who: Option<RawWho>,
    /// "Set up to N ..." / "rest up to N ...": the controller chooses 0 to N (rule 4-8-1).
    #[serde(default)]
    up_to: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDrawDiscard {
    draw: u32,
    discard: u32,
    #[serde(default)]
    who: Option<RawWho>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCancel {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDelayed {
    actions: Vec<Value>,
    /// `end-of-turn` (default), `end-of-battle` or `start-of-main-phase` (with `whose`).
    #[serde(default = "end_of_turn")]
    at: String,
    /// With `start-of-main-phase`: whose next Main Phase (`self` or `opponent`).
    #[serde(default)]
    whose: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PMay {
    actions: Vec<Value>,
    /// `opponent`: the controller's opponent is asked ("your opponent may ...").
    #[serde(default)]
    chooser: Option<String>,
    /// Yes is offered only while these hold.
    #[serde(default)]
    conditions: Vec<Value>,
    /// What happens after a no ("If they do not, ...").
    #[serde(default, rename = "else")]
    otherwise: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PIf {
    conditions: Vec<Value>,
    actions: Vec<Value>,
    #[serde(default, rename = "else")]
    otherwise: Vec<Value>,
}
fn end_of_turn() -> String {
    "end-of-turn".to_string()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PChoose {
    options: Vec<Vec<Value>>,
    #[serde(default)]
    chooser: Option<String>,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawBonusTarget {
    #[serde(rename = "self")]
    SelfCard,
    ChosenAlly,
    Chosen,
    AttackedUnit,
    AttackingUnit,
    ThatCard,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PBonus {
    stat: String,
    amount: i64,
    /// "Set the power to 0" (rule 4-12): the amount is minus the unit's value when the effect resolves (`amount` must be 0).
    #[serde(default)]
    to_zero: bool,
    /// `{"by": amount, "every": n}`: the amount is multiplied by floor(by / every).
    #[serde(default)]
    scale: Option<RawScale>,
    target: RawBonusTarget,
    /// `end-of-turn` (default) or `until-end-of-battle`.
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSetBase {
    stat: String,
    #[serde(default)]
    value: Option<i64>,
    /// Instead of `value`: the stat of another card, read when the block resolves: `opponent-leader`, `that-card` or `attacking-unit`.
    #[serde(default)]
    copy: Option<String>,
    target: RawBonusTarget,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSelect {
    filter: RawFilter,
    #[serde(default)]
    chooser: Option<RawChooser>,
    pick: RawPick,
    /// The picked card is also kept for a later `play` of source `picked`.
    #[serde(default)]
    keep: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScale {
    by: Value,
    #[serde(default)]
    every: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PLookTop {
    count: u32,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    order_rest: bool,
    /// The most cards taken, one at a time ("up to N"; given, the player may always stop). Default 1.
    #[serde(default)]
    take: Option<u32>,
    /// Where the rest go: `bottom` (default), `top`, `top-or-bottom` or `trash`.
    #[serde(default)]
    rest: Option<String>,
    /// The taken card is played (free) instead of moved to `to`.
    #[serde(default)]
    play: bool,
    #[serde(default)]
    rested: bool,
    /// The cards are revealed to every player, not only looked at.
    #[serde(default)]
    reveal: bool,
    /// The taken card goes face up on top of `to` (a damage zone).
    #[serde(default)]
    face_up: bool,
    /// "Look at up to N cards": the player first chooses how many cards to look at (0 to `count`).
    #[serde(default)]
    count_up_to: bool,
    /// Put the taken card at the top of a damage zone, even face down.
    #[serde(default)]
    top: bool,
    /// Publish the identity of a card taken face down, without exposing the other looked-at cards.
    #[serde(default)]
    reveal_taken: bool,
    #[serde(default)]
    private_take: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSearch {
    filter: RawFilter,
    to: String,
    #[serde(default)]
    shuffle: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PDetach {
    count: u32,
    #[serde(default)]
    target: Option<RawDetachTarget>,
    #[serde(default)]
    filter: Option<RawFilter>,
    #[serde(default)]
    chooser: Option<RawChooser>,
    #[serde(default)]
    pick: Option<RawPick>,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawDetachTarget {
    #[serde(rename = "self")]
    SelfCard,
    Chosen,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PAddToDamage {
    from: String,
    #[serde(default)]
    count: Option<u32>,
    #[serde(default)]
    face_up: bool,
    #[serde(default)]
    who: Option<RawWho>,
    /// "Up to N": the player first chooses how many (rule 4-8-1).
    #[serde(default)]
    up_to: bool,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum RawWhose {
    Yours,
    Theirs,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondTurn {
    whose: RawWhose,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondCount {
    filter: RawFilter,
    op: RawOp,
    value: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCheck {
    conditions: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondCompare {
    left: Value,
    op: RawOp,
    right: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondAny {
    of: Vec<Vec<Value>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondRested {
    /// `true` (default): the card is tired; `false`: it is untired.
    #[serde(default)]
    is: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondAttached {
    op: RawOp,
    value: i64,
}
#[derive(Deserialize, Clone, Copy)]
enum RawOp {
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = "!=")]
    Ne,
}
impl From<RawOp> for Op {
    fn from(o: RawOp) -> Op {
        match o {
            RawOp::Lt => Op::Lt,
            RawOp::Le => Op::Le,
            RawOp::Eq => Op::Eq,
            RawOp::Ge => Op::Ge,
            RawOp::Gt => Op::Gt,
            RawOp::Ne => Op::Ne,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondCounter {
    counter: String,
    op: RawOp,
    value: i64,
    #[serde(default)]
    who: Option<RawWho>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PCondZone {
    zone: String,
    op: RawOp,
    value: i64,
    #[serde(default)]
    who: Option<RawWho>,
}

// ---------------------------------------------------------------- helpers

fn join(prefix: &str, field: &str) -> String {
    if prefix.is_empty() {
        field.to_string()
    } else if field.is_empty() || field == "." {
        prefix.to_string()
    } else if field.starts_with('[') {
        format!("{prefix}{field}")
    } else {
        format!("{prefix}.{field}")
    }
}

fn path_error(file: &str, prefix: &str, e: serde_path_to_error::Error<serde_json::Error>) -> PackError {
    let path = e.path().to_string();
    let inner = e.into_inner();
    PackError::new(file, join(prefix, &path), inner.to_string())
}

/// Walks a whole JSON document and fails on any object that repeats a key. serde_json
/// otherwise lets the last duplicate win silently in maps and in untyped values.
struct NoDuplicateKeys;

impl<'de> serde::de::DeserializeSeed<'de> for NoDuplicateKeys {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for NoDuplicateKeys {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_none<E>(self) -> Result<(), E> {
        Ok(())
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while seq.next_element_seed(NoDuplicateKeys)?.is_some() {}
        Ok(())
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        while let Some(k) = map.next_key::<String>()? {
            if !seen.insert(k.clone()) {
                return Err(serde::de::Error::custom(format!("duplicate key `{k}`")));
            }
            map.next_value_seed(NoDuplicateKeys)?;
        }
        Ok(())
    }
}

pub(crate) fn parse_file<T: DeserializeOwned>(file: &str, text: &str) -> Result<T, PackError> {
    {
        let mut de = serde_json::Deserializer::from_str(text);
        // Syntax errors are reported by the typed parse below; this pass only looks for repeats.
        if let Err(e) = serde_path_to_error::deserialize::<_, NoDuplicateKeysResult>(&mut de) {
            if e.inner().to_string().starts_with("duplicate key") {
                return Err(path_error(file, "", e));
            }
        }
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let value: T = serde_path_to_error::deserialize(&mut de).map_err(|e| path_error(file, "", e))?;
    de.end().map_err(|e| PackError::new(file, "", e.to_string()))?;
    Ok(value)
}

/// Adapter so the duplicate-key walk can run through `serde_path_to_error` (which wants a
/// `Deserialize` type, not a seed).
struct NoDuplicateKeysResult;
impl<'de> Deserialize<'de> for NoDuplicateKeysResult {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        serde::de::DeserializeSeed::deserialize(NoDuplicateKeys, d).map(|()| NoDuplicateKeysResult)
    }
}

fn from_value<T: DeserializeOwned>(file: &str, prefix: &str, v: Value) -> Result<T, PackError> {
    serde_path_to_error::deserialize(v).map_err(|e| path_error(file, prefix, e))
}

fn bounded(file: &str, field: impl Into<String>, n: i64) -> Result<(), PackError> {
    if n.unsigned_abs() > MAX_ABS_VALUE as u64 {
        Err(PackError::new(file, field, format!("value {n} is out of range (absolute value must be at most {MAX_ABS_VALUE})")))
    } else {
        Ok(())
    }
}

fn find(names: impl Iterator<Item = impl AsRef<str>>, name: &str) -> Option<usize> {
    names.enumerate().find(|(_, n)| n.as_ref() == name).map(|(i, _)| i)
}

fn check_unique(file: &str, field: &str, names: &[&str]) -> Result<(), PackError> {
    for (i, n) in names.iter().enumerate() {
        if n.is_empty() {
            return Err(PackError::new(file, format!("{field}[{i}].name"), "name must not be empty"));
        }
        if names[..i].contains(n) {
            return Err(PackError::new(file, format!("{field}[{i}].name"), format!("duplicate name `{n}`")));
        }
    }
    Ok(())
}

pub(crate) fn fnv1a(hash: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *hash ^= *b as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

// ---------------------------------------------------------------- ruleset

struct Names<'a> {
    players: usize,
    zones: Vec<&'a str>,
    counters: Vec<&'a str>,
    stats: Vec<&'a str>,
}

fn zone_ref(file: &str, field: String, n: &Names, name: &str) -> Result<usize, PackError> {
    find(n.zones.iter(), name)
        .ok_or_else(|| PackError::new(file, field, format!("unknown zone `{name}`")))
}
fn counter_ref(file: &str, field: String, n: &Names, name: &str) -> Result<usize, PackError> {
    find(n.counters.iter(), name)
        .ok_or_else(|| PackError::new(file, field, format!("unknown counter `{name}`")))
}
fn stat_ref(file: &str, field: String, n: &Names, name: &str) -> Result<usize, PackError> {
    find(n.stats.iter(), name)
        .ok_or_else(|| PackError::new(file, field, format!("unknown stat `{name}` (not declared in the ruleset `stats`)")))
}

fn compile_tags(r: &Option<RawTags>) -> TagTest {
    match r {
        None => TagTest::default(),
        Some(t) => TagTest { any: t.any.clone(), all: t.all.clone(), not: t.not.clone() },
    }
}

/// Compile a card filter. `default_side` applies when the data names none.
fn compile_filter(
    file: &str,
    f: &str,
    zones: &[ZoneDef],
    kinds: &[KindDef],
    stats: &[String],
    flag_names: &[String],
    board: usize,
    raw: Option<&RawFilter>,
    default_side: Side,
) -> Result<Filter, PackError> {
    let Some(r) = raw else {
        return Ok(Filter::new(default_side, board));
    };
    let side = match r.side {
        None => default_side,
        Some(RawSide::SelfSide) => Side::SelfSide,
        Some(RawSide::Opponent) => Side::Opponent,
        Some(RawSide::Any) => Side::Any,
    };
    let kind_of = |field: String, k: &String| -> Result<usize, PackError> {
        kinds.iter().position(|x| &x.name == k).ok_or_else(|| PackError::new(file, field, format!("unknown card kind `{k}`")))
    };
    let (kind, extra_kinds) = match (&r.kind, r.kinds.is_empty()) {
        (Some(_), false) => return Err(PackError::new(file, join(f, "kinds"), "use either `kind` or `kinds`, not both")),
        (Some(k), true) => (Some(kind_of(join(f, "kind"), k)?), Vec::new()),
        (None, true) => (None, Vec::new()),
        (None, false) => {
            let mut all = Vec::new();
            for (i, k) in r.kinds.iter().enumerate() {
                let ki = kind_of(format!("{}[{i}]", join(f, "kinds")), k)?;
                if !all.contains(&ki) {
                    all.push(ki);
                }
            }
            (Some(all[0]), all[1..].to_vec())
        }
    };
    let zone_of = |field: String, z: &String| -> Result<usize, PackError> {
        zones.iter().position(|x| &x.name == z).ok_or_else(|| PackError::new(file, field, format!("unknown zone `{z}`")))
    };
    let (zone, extra_zones) = match (&r.zone, r.zones.is_empty()) {
        (Some(_), false) => return Err(PackError::new(file, join(f, "zones"), "use either `zone` or `zones`, not both")),
        (Some(z), true) => (zone_of(join(f, "zone"), z)?, Vec::new()),
        (None, true) => (board, Vec::new()),
        (None, false) => {
            let mut all = Vec::new();
            for (i, z) in r.zones.iter().enumerate() {
                let zi = zone_of(format!("{}[{i}]", join(f, "zones")), z)?;
                if all.contains(&zi) {
                    return Err(PackError::new(file, format!("{}[{i}]", join(f, "zones")), format!("zone `{z}` is listed twice")));
                }
                all.push(zi);
            }
            (all[0], all[1..].to_vec())
        }
    };
    let mut cmp = Vec::new();
    let mut stat_vs = Vec::new();
    for (i, c) in r.stats.iter().enumerate() {
        let si = stats.iter().position(|x| *x == c.stat).ok_or_else(|| {
            PackError::new(file, format!("{}[{i}].stat", join(f, "stats")), format!("unknown stat `{}` (not declared in the ruleset `stats`)", c.stat))
        })?;
        match (c.value, &c.amount) {
            (Some(v), None) => {
                bounded(file, format!("{}[{i}].value", join(f, "stats")), v)?;
                cmp.push((si, c.op.into(), v));
            }
            (None, Some(a)) => {
                let a = compile_amount(file, &format!("{}[{i}].amount", join(f, "stats")), zones, kinds, stats, flag_names, board, a)?;
                stat_vs.push((si, c.op.into(), a));
            }
            _ => return Err(PackError::new(file, format!("{}[{i}]", join(f, "stats")), "a stat comparison needs exactly one of `value` and `amount`")),
        }
    }
    let mut base_stats = Vec::new();
    for (i, c) in r.base_stats.iter().enumerate() {
        let si = stats.iter().position(|x| *x == c.stat).ok_or_else(|| {
            PackError::new(file, format!("{}[{i}].stat", join(f, "base_stats")), format!("unknown stat `{}` (not declared in the ruleset `stats`)", c.stat))
        })?;
        let Some(v) = c.value else {
            return Err(PackError::new(file, format!("{}[{i}].value", join(f, "base_stats")), "a base-stat comparison needs a `value`"));
        };
        if c.amount.is_some() {
            return Err(PackError::new(file, format!("{}[{i}].amount", join(f, "base_stats")), "a base-stat comparison takes a fixed `value`"));
        }
        bounded(file, format!("{}[{i}].value", join(f, "base_stats")), v)?;
        base_stats.push((si, c.op.into(), v));
    }
    let mut has_trigger = Vec::new();
    for (key, list, has) in [("has_trigger", &r.has_trigger, true), ("lacks_trigger", &r.lacks_trigger, false)] {
        for (i, t) in list.iter().enumerate() {
            let tr = trigger_by_name(t).ok_or_else(|| PackError::new(file, format!("{}[{i}]", join(f, key)), format!("unknown trigger `{t}`")))?;
            has_trigger.push((tr, has));
        }
    }
    if r.rested.is_some() {
        for z in std::iter::once(zone).chain(extra_zones.iter().copied()) {
            if !zones[z].restable {
                return Err(PackError::new(file, join(f, "rested"), format!("zone `{}` is not restable", zones[z].name)));
            }
        }
    }
    let mut flag_test = FlagTest::default();
    if let Some(t) = &r.flags {
        let conv = |field: &str, names: &Vec<String>| -> Result<Vec<usize>, PackError> {
            names
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    flag_names.iter().position(|x| x == n).ok_or_else(|| {
                        PackError::new(file, format!("{}[{i}]", join(&join(f, "flags"), field)), format!("unknown flag `{n}` (not declared in the ruleset `flags`)"))
                    })
                })
                .collect()
        };
        flag_test = FlagTest { any: conv("any", &t.any)?, all: conv("all", &t.all)?, not: conv("not", &t.not)? };
    }
    // Alternatives ("your Characters or [Name]"): same side; their zones (or the main filter's) make the main filter's zones
    // when it names none.
    let mut either = Vec::new();
    if !r.either.is_empty() {
        if r.either.len() < 2 || r.either.len() > 8 {
            return Err(PackError::new(file, join(f, "either"), "list 2 to 8 alternatives"));
        }
        let main_zones = !(r.zone.is_none() && r.zones.is_empty());
        for (i, a) in r.either.iter().enumerate() {
            let af = format!("{}[{i}]", join(f, "either"));
            if a.side.is_some_and(|s| !matches!((s, side), (RawSide::SelfSide, Side::SelfSide) | (RawSide::Opponent, Side::Opponent) | (RawSide::Any, Side::Any))) {
                return Err(PackError::new(file, join(&af, "side"), "an alternative has the side of the whole filter (leave it out)"));
            }
            if !a.either.is_empty() || a.other_than_source || a.only_source || a.stats.iter().any(|c| c.amount.is_some()) {
                return Err(PackError::new(file, &af, "an alternative tests the card only: no `either`, `other_than_source`, `only_source` or `amount`"));
            }
            let mut alt = compile_filter(file, &af, zones, kinds, stats, flag_names, board, Some(a), side)?;
            // Without zones of its own an alternative takes the whole filter's (or, with none there either, the default zone).
            if a.zone.is_none() && a.zones.is_empty() && main_zones {
                alt.zone = zone;
                alt.extra_zones = extra_zones.clone();
            }
            either.push(alt);
        }
    }
    let (zone, extra_zones) = if !either.is_empty() && r.zone.is_none() && r.zones.is_empty() {
        let mut all: Vec<usize> = Vec::new();
        for a in &either {
            for z in a.zones() {
                if !all.contains(&z) {
                    all.push(z);
                }
            }
        }
        (all[0], all[1..].to_vec())
    } else {
        (zone, extra_zones)
    };
    if r.rested.is_some() {
        for z in std::iter::once(zone).chain(extra_zones.iter().copied()) {
            if !zones[z].restable {
                return Err(PackError::new(file, join(f, "rested"), format!("zone `{}` is not restable", zones[z].name)));
            }
        }
    }
    if r.face_up.is_some() {
        for z in std::iter::once(zone).chain(extra_zones.iter().copied()) {
            if zones[z].damage.is_none() && zones[z].visibility == Visibility::Public {
                return Err(PackError::new(file, join(f, "face_up"), format!("zone `{}` is open to everyone (only the cards of a damage zone or of a hidden zone lie face up or down)", zones[z].name)));
            }
        }
    }
    let attached_count = match &r.attached_count {
        None => None,
        Some(a) => {
            let op = Op::from(a.op);
            // "N or more cards given" (N >= 1): the card has given cards, so `attached` holds too
            if !(matches!(op, Op::Ge | Op::Eq) && a.value >= 1 || op == Op::Gt && a.value >= 0) || a.value > 1000 || r.attached == Some(false) {
                return Err(PackError::new(file, join(f, "attached_count"), "a count of given cards needs at least one: `>=` or `==` with 1 or more, or `>`"));
            }
            Some((op, a.value))
        }
    };
    let that_card = match &r.that_card {
        None => None,
        Some(t) if !(t.same_name || t.other_colors || t.not) => return Err(PackError::new(file, join(f, "that_card"), "name at least one test: `same_name`, `other_colors` or `not`")),
        Some(t) => Some(ThatRel { same_name: t.same_name, other_colors: t.other_colors, not: t.not }),
    };
    let mut attached_vs = Vec::new();
    for (i, c) in r.attached_vs.iter().enumerate() {
        let si = stats.iter().position(|x| *x == c.stat).ok_or_else(|| PackError::new(file, format!("{}[{i}].stat", join(f, "attached_vs")), format!("unknown stat `{}`", c.stat)))?;
        attached_vs.push((si, Op::from(c.op)));
    }
    Ok(Filter {
        that_card,
        attached_vs,
        face_up: r.face_up,
        either,
        side,
        kind,
        zone,
        extra_zones,
        stats: cmp,
        rested: r.rested,
        attached: if attached_count.is_some() { Some(true) } else { r.attached },
        attached_count,
        traits: compile_tags(&r.traits),
        colors: compile_tags(&r.colors),
        names: compile_tags(&r.names),
        attributes: compile_tags(&r.attributes),
        flags: flag_test,
        name_contains: r.name_contains.clone(),
        trait_contains: r.trait_contains.clone(),
        no_trait_contains: r.no_trait_contains.clone(),
        exclude_source: r.other_than_source,
        only_source: r.only_source,
        extra_kinds,
        base_stats,
        stat_vs,
        has_trigger,
        multicolored: r.multicolored,
        no_text: r.no_text,
    })
}

/// An amount: `{"value": n}`, `{"cards": filter}`, `{"attached": filter}` or `{"sum": [amount, ...]}` (exactly one key).
#[allow(clippy::too_many_arguments)]
fn compile_amount(file: &str, f: &str, zones: &[ZoneDef], kinds: &[KindDef], stats: &[String], flag_names: &[String], board: usize, v: &Value) -> Result<Amount, PackError> {
    let Some(m) = v.as_object().filter(|m| m.len() == 1) else {
        return Err(PackError::new(file, f, "an amount is an object with exactly one of `value`, `cards`, `attached`, `sum`, `number`, `total` or `names`"));
    };
    let (k, x) = m.iter().next().unwrap();
    Ok(match k.as_str() {
        "value" => {
            let n = x.as_i64().ok_or_else(|| PackError::new(file, join(f, "value"), "must be a whole number"))?;
            bounded(file, join(f, "value"), n)?;
            Amount::Value(n)
        }
        "cards" | "attached" => {
            let raw: RawFilter = from_value(file, &join(f, k), x.clone())?;
            let flt = compile_filter(file, &join(f, k), zones, kinds, stats, flag_names, board, Some(&raw), Side::SelfSide)?;
            if !flt.stat_vs.is_empty() {
                return Err(PackError::new(file, join(f, k), "an amount's filter cannot itself compare with an amount"));
            }
            if k == "cards" { Amount::Cards(flt) } else { Amount::Attached(flt) }
        }
        "sum" => {
            let list = x.as_array().filter(|a| !a.is_empty() && a.len() <= 8).ok_or_else(|| PackError::new(file, join(f, "sum"), "a list of 1 to 8 amounts"))?;
            let mut out = Vec::new();
            for (i, y) in list.iter().enumerate() {
                out.push(compile_amount(file, &format!("{}[{i}]", join(f, "sum")), zones, kinds, stats, flag_names, board, y)?);
            }
            Amount::Sum(out)
        }
        // the number the effect remembers (a counted pick, `set-number`, a chosen number)
        "number" => {
            if x.as_bool() != Some(true) {
                return Err(PackError::new(file, join(f, "number"), "write `\"number\": true`"));
            }
            Amount::Number
        }
        // the total of a stat over cards, or how many different names they have: public zones only (the values are read from the
        // cards themselves, which a viewer must be able to see)
        "total" | "names" => {
            let (raw, stat) = if k == "total" {
                let t: RawTotal = from_value(file, &join(f, k), x.clone())?;
                let si = stats.iter().position(|s| *s == t.stat).ok_or_else(|| PackError::new(file, join(&join(f, k), "stat"), format!("unknown stat `{}`", t.stat)))?;
                (t.filter, si)
            } else {
                (from_value::<RawFilter>(file, &join(f, k), x.clone())?, 0)
            };
            let flt = compile_filter(file, &join(f, k), zones, kinds, stats, flag_names, board, Some(&raw), Side::SelfSide)?;
            if !flt.stat_vs.is_empty() {
                return Err(PackError::new(file, join(f, k), "an amount's filter cannot itself compare with an amount"));
            }
            if flt.zones().any(|z| zones[z].visibility != Visibility::Public) {
                return Err(PackError::new(file, join(f, k), "a total or a count of names reads the cards themselves: public zones only"));
            }
            if k == "total" { Amount::Total(flt, stat) } else { Amount::Names(flt) }
        }
        // the printed value of a stat of "that card" (a revealed card)
        "that_card" => {
            let st = x.as_str().ok_or_else(|| PackError::new(file, join(f, "that_card"), "name a stat"))?;
            let si = stats.iter().position(|s| s == st).ok_or_else(|| PackError::new(file, join(f, "that_card"), format!("unknown stat `{st}`")))?;
            Amount::ThatCard(si)
        }
        other => return Err(PackError::new(file, join(f, other), "an amount is one of `value`, `cards`, `attached`, `sum`, `number`, `total`, `names` or `that_card`")),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTotal {
    filter: RawFilter,
    stat: String,
}

fn compile_scale(file: &str, f: &str, rs: &Ruleset, sc: &RawScale) -> Result<Scale, PackError> {
    let every = sc.every.unwrap_or(1);
    if !(1..=1000).contains(&every) {
        return Err(PackError::new(file, join(f, "every"), "must be between 1 and 1000"));
    }
    let by = compile_amount(file, &join(f, "by"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, &sc.by)?;
    Ok(Scale { by, every })
}

/// Does the condition (or one inside it) read the record of the turn?
fn cond_reads_turn(c: &Cond) -> bool {
    match c {
        Cond::ThisTurn { .. } => true,
        Cond::Any(alts) => alts.iter().flatten().any(cond_reads_turn),
        _ => false,
    }
}

/// Every trigger name a card file may use (the error message for an unknown trigger lists these; a test checks each one parses).
pub(crate) const TRIGGER_NAMES: &[&str] = &[
    "activate",
    "on-play",
    "on-attack",
    "on-destroyed",
    "on-taken",
    "on-response",
    "start-of-turn",
    "start-of-opponent-turn",
    "end-of-turn",
    "end-of-opponent-turn",
    "on-block",
    "on-attacked",
    "on-leave",
    "on-card-played",
    "on-opponent-attack",
    "on-battle-end",
    "on-resources-returned",
    "on-card-destroyed",
    "on-card-activated",
    "on-rested",
    "on-hit",
    "instead-of-destroy",
    "instead-of-destroy-in-battle",
    "instead-of-leave",
    "on-discarded",
    "on-trigger-activated",
    "on-buffer-left",
    "on-destroy-in-battle",
    "on-own-attack",
    "on-damaged",
    "on-given",
    "on-draw",
    "on-buffer-empty",
    "start-of-game",
    "instead-of-rest",
    "instead-of-damage",
    "on-damage-dealt",
    "on-attacked-after-redirect",
];

/// A trigger by the name card files use.
pub(crate) fn trigger_by_name(s: &str) -> Option<Trigger> {
    Some(match s {
        "activate" => Trigger::Activate,
        "on-play" => Trigger::OnPlay,
        "on-attack" => Trigger::OnAttack,
        "on-destroyed" => Trigger::OnDestroyed,
        "on-taken" => Trigger::OnTaken,
        "on-response" => Trigger::OnResponse,
        "start-of-turn" => Trigger::StartOfTurn,
        "start-of-opponent-turn" => Trigger::StartOfOpponentTurn,
        "end-of-turn" => Trigger::EndOfTurn,
        "end-of-opponent-turn" => Trigger::EndOfOpponentTurn,
        "on-block" => Trigger::OnBlock,
        "on-attacked" => Trigger::OnAttacked,
        "on-leave" => Trigger::OnLeave,
        "on-card-played" => Trigger::OnCardPlayed,
        "on-opponent-attack" => Trigger::OnOpponentAttack,
        "on-battle-end" => Trigger::OnBattleEnd,
        "on-resources-returned" => Trigger::OnResourcesReturned,
        "on-card-destroyed" | "on-ko" => Trigger::OnCardDestroyed,
        "on-card-activated" => Trigger::OnCardActivated,
        "on-rested" => Trigger::OnRested,
        "on-hit" => Trigger::OnHit,
        "instead-of-destroy" | "instead-of-ko" => Trigger::InsteadOfDestroy,
        "instead-of-destroy-in-battle" | "instead-of-ko-in-battle" => Trigger::InsteadOfDestroyInBattle,
        "instead-of-leave" => Trigger::InsteadOfLeave,
        "on-discarded" => Trigger::OnDiscarded,
        "on-trigger-activated" => Trigger::OnTriggerActivated,
        "on-buffer-left" | "on-life-left" => Trigger::OnBufferLeft,
        "on-destroy-in-battle" | "on-battle-ko" => Trigger::OnDestroyInBattle,
        "on-own-attack" => Trigger::OnOwnAttack,
        "on-damaged" => Trigger::OnDamaged,
        "on-given" => Trigger::OnGiven,
        "on-draw" => Trigger::OnDraw,
        "on-buffer-empty" | "on-life-empty" => Trigger::OnBufferEmpty,
        "start-of-game" => Trigger::OnGameStart,
        "instead-of-rest" => Trigger::InsteadOfRest,
        "instead-of-damage" => Trigger::InsteadOfDamage,
        "on-damage-dealt" => Trigger::OnDamageDealt,
        "on-attacked-after-redirect" => Trigger::OnAttackedAfterRedirect,
        _ => return None,
    })
}

/// Filters that are not evaluated for one particular effect (attack, redirect, `when`, search, discard cost) cannot
/// say "other than this card".
fn no_source_filter(file: &str, f: &str, flt: &Filter) -> Result<(), PackError> {
    if flt.exclude_source {
        return Err(PackError::new(file, join(f, "other_than_source"), "`other_than_source` is only allowed in a selector, a `count` condition or a continuous effect"));
    }
    if flt.only_source {
        return Err(PackError::new(file, join(f, "only_source"), "`only_source` is only allowed in a selector or a condition"));
    }
    if !flt.stat_vs.is_empty() {
        return Err(PackError::new(file, join(f, "stats"), "a stat compared with an `amount` is only allowed in a selector or a condition"));
    }
    Ok(())
}

/// A payment: a counter (`pay`) or tiring cards of a restable zone (`pay_rest`), exactly one.
fn compile_pay(file: &str, f: &str, n: &Names, zones: &[ZoneDef], pay: &Option<String>, pay_rest: &Option<String>) -> Result<Pay, PackError> {
    match (pay, pay_rest) {
        (Some(c), None) => Ok(Pay::Counter(counter_ref(file, join(f, "pay"), n, c)?)),
        (None, Some(z)) => {
            let zi = zone_ref(file, join(f, "pay_rest"), n, z)?;
            if !zones[zi].restable {
                return Err(PackError::new(file, join(f, "pay_rest"), format!("zone `{z}` is not restable (paying tires its cards)")));
            }
            Ok(Pay::Rest(zi))
        }
        _ => Err(PackError::new(file, f, "needs exactly one of `pay` (a counter) and `pay_rest` (a restable zone)")),
    }
}

fn compile_step(file: &str, field: &str, n: &Names, zones: &[ZoneDef], s: &RawStep, in_setup: bool) -> Result<Step, PackError> {
    Ok(match s {
        RawStep::Shuffle { zone } => Step::Shuffle { zone: zone_ref(file, join(field, "zone"), n, zone)? },
        RawStep::FillDamage { stat, count } => {
            if !in_setup {
                return Err(PackError::new(file, field, "`fill-damage` is only allowed in `setup`"));
            }
            let fill = match (stat, count) {
                (Some(stat), None) => BufferFill::PrimaryUnitStat(stat_ref(file, join(field, "stat"), n, stat)?),
                (None, Some(count)) if (1..=MAX_DECK_SIZE).contains(count) => BufferFill::Fixed(*count),
                _ => return Err(PackError::new(file, field, "`fill-damage` needs either a `stat` or a `count` between 1 and 1000")),
            };
            Step::FillDamage { fill }
        }
        RawStep::Draw { from, to, count, schedule, cap } => Step::Draw {
            from: zone_ref(file, join(field, "from"), n, from)?,
            to: zone_ref(file, join(field, "to"), n, to)?,
            cap: match cap {
                None => None,
                Some(c) if *c == 0 || *c > 100_000 => return Err(PackError::new(file, join(field, "cap"), "must be between 1 and 100000")),
                Some(c) => Some(*c),
            },
            schedule: {
                if in_setup && !schedule.is_empty() {
                    return Err(PackError::new(file, join(field, "schedule"), "a schedule is by turn: use it in a phase, not in `setup`"));
                }
                let mut out = Vec::new();
                for (i, r) in schedule.iter().enumerate() {
                    let f = format!("{}[{i}]", join(field, "schedule"));
                    let seat = match &r.seat {
                        RawSeatSel::Seat(x) if *x < n.players => SeatSel::Seat(*x),
                        RawSeatSel::Seat(_) => return Err(PackError::new(file, join(&f, "seat"), "no such seat")),
                        RawSeatSel::Named(nm) => match nm.as_str() {
                            "first-player" => SeatSel::FirstPlayer,
                            "not-first-player" => SeatSel::NotFirstPlayer,
                            "all" => SeatSel::All,
                            _ => return Err(PackError::new(file, join(&f, "seat"), "expected a seat number, `first-player`, `not-first-player` or `all`")),
                        },
                    };
                    if r.turn > 1_000_000 || r.count > 1000 {
                        return Err(PackError::new(file, &f, "turn or count too large"));
                    }
                    out.push(SchedRule { seat, turn: r.turn, count: r.count });
                }
                out
            },
            count: match count {
                RawCount::One(c) => vec![*c; n.players],
                RawCount::PerSeat(a) => {
                    if a.len() != n.players {
                        return Err(PackError::new(
                            file,
                            join(field, "count"),
                            format!("a per-seat count needs one number per player ({}), found {}", n.players, a.len()),
                        ));
                    }
                    a.clone()
                }
            },
        },
        RawStep::Unrest { zone } => {
            let z = zone_ref(file, join(field, "zone"), n, zone)?;
            if !zones[z].restable {
                return Err(PackError::new(file, join(field, "zone"), format!("zone `{zone}` is not restable")));
            }
            Step::Unrest { zone: z }
        }
        RawStep::AddCounter { counter, amount } => {
            bounded(file, join(field, "amount"), *amount)?;
            Step::AddCounter { counter: counter_ref(file, join(field, "counter"), n, counter)?, amount: *amount }
        }
        RawStep::CopyCounter { from, to } => Step::CopyCounter {
            from: counter_ref(file, join(field, "from"), n, from)?,
            to: counter_ref(file, join(field, "to"), n, to)?,
        },
        RawStep::ExpireBonuses => Step::ExpireBonuses,
        RawStep::ReturnAttached { scope } => Step::ReturnAttached { active_only: matches!(scope, Some(RawScope::Active)) },
        RawStep::FirstPlayer { mode, seat } => {
            if !in_setup {
                return Err(PackError::new(file, field, "`first-player` is only allowed in `setup`"));
            }
            Step::FirstPlayer {
                mode: match (mode, seat) {
                    (RawFirstMode::Flip, None) => FirstMode::Flip,
                    (RawFirstMode::FlipChoice, None) => FirstMode::FlipChoice,
                    (RawFirstMode::FlipChoice, Some(_)) => {
                        return Err(PackError::new(file, join(field, "seat"), "the seat that chooses is decided by the seeded flip"));
                    }
                    (RawFirstMode::Flip, Some(_)) => {
                        return Err(PackError::new(file, join(field, "seat"), "a seeded flip has no deciding seat"));
                    }
                    (RawFirstMode::Choice, Some(s)) if *s < n.players => FirstMode::Choice { seat: *s },
                    (RawFirstMode::Choice, Some(_)) => {
                        return Err(PackError::new(file, join(field, "seat"), "no such seat"));
                    }
                    (RawFirstMode::Choice, None) => {
                        return Err(PackError::new(file, join(field, "seat"), "mode `choice` needs the deciding `seat`"));
                    }
                },
            }
        }
        RawStep::Mulligan => {
            if !in_setup {
                return Err(PackError::new(file, field, "`mulligan` is only allowed in `setup`"));
            }
            Step::Mulligan
        }
        RawStep::StartEffects => {
            if !in_setup {
                return Err(PackError::new(file, field, "`start-effects` is only allowed in `setup`"));
            }
            Step::StartEffects
        }
    })
}

fn compile_ruleset(file: &str, r: RawRuleset) -> Result<Ruleset, PackError> {
    let e = |f: &str, m: &str| PackError::new(file, f, m);
    if r.id.is_empty() || r.version.is_empty() {
        return Err(e("id", "id and version must not be empty"));
    }
    if r.players < 2 || r.players > MAX_PLAYERS {
        return Err(e("players", &format!("must be between 2 and {MAX_PLAYERS}")));
    }
    for (i, s) in r.stats.iter().enumerate() {
        if s.name.is_empty() || r.stats[..i].iter().any(|o| o.name == s.name) {
            return Err(e(&format!("stats[{i}].name"), "stat names must be non-empty and unique"));
        }
        bounded(file, format!("stats[{i}].min"), s.min)?;
    }
    check_unique(file, "zones", &r.zones.iter().map(|z| z.name.as_str()).collect::<Vec<_>>())?;
    check_unique(file, "counters", &r.counters.iter().map(|z| z.name.as_str()).collect::<Vec<_>>())?;
    check_unique(file, "kinds", &r.kinds.iter().map(|z| z.name.as_str()).collect::<Vec<_>>())?;
    check_unique(file, "phases", &r.phases.iter().map(|z| z.name.as_str()).collect::<Vec<_>>())?;
    let action_name = |a: &RawAction| match a {
        RawAction::Play { name, .. } | RawAction::Attack { name, .. } | RawAction::Attach { name, .. } | RawAction::Activate { name } => name.clone(),
    };
    let anames: Vec<String> = r.actions.iter().map(action_name).collect();
    check_unique(file, "actions", &anames.iter().map(|s| s.as_str()).collect::<Vec<_>>())?;

    let n = Names {
        players: r.players as usize,
        zones: r.zones.iter().map(|z| z.name.as_str()).collect(),
        counters: r.counters.iter().map(|z| z.name.as_str()).collect(),
        stats: r.stats.iter().map(|s| s.name.as_str()).collect(),
    };
    let n_flags: Vec<String> = r.flags.iter().map(|f| f.name.clone()).collect();
    let zones: Vec<ZoneDef> = r
        .zones
        .iter()
        .map(|z| ZoneDef {
            name: z.name.clone(),
            capacity: z.capacity,
            visibility: match z.visibility {
                RawVisibility::Owner => Visibility::Owner,
                RawVisibility::Public => Visibility::Public,
                RawVisibility::Hidden => Visibility::Hidden,
            },
            ordered: z.ordered,
            restable: z.restable,
            damage: None,
        })
        .collect();
    let mut zones = zones;
    let mut damage_zone: Option<usize> = None;
    for (i, z) in r.zones.iter().enumerate() {
        if let Some(d) = &z.damage_zone {
            let f = format!("zones[{i}].damage_zone");
            if damage_zone.is_some() {
                return Err(e(&f, "only one zone may be the damage zone"));
            }
            let to = zone_ref(file, join(&f, "to"), &n, &d.to)?;
            if to == i {
                return Err(e(&join(&f, "to"), "cards cannot leave the damage zone into itself"));
            }
            if !zones[i].ordered {
                return Err(e(&f, "the damage zone must be ordered (cards leave from the top)"));
            }
            let reveal_to = match &d.reveal_to {
                None => None,
                Some(rz) => {
                    let ri = zone_ref(file, join(&f, "reveal_to"), &n, rz)?;
                    if zones[ri].visibility != Visibility::Public || ri == i {
                        return Err(e(&join(&f, "reveal_to"), "the reveal zone must be a public zone other than the damage zone"));
                    }
                    if !d.triggers {
                        return Err(e(&join(&f, "reveal_to"), "`reveal_to` needs `triggers: true` (it reveals a card whose effect is used)"));
                    }
                    Some(ri)
                }
            };
            let finish_to = d.finish_to.as_ref().map(|zone| zone_ref(file, join(&f, "finish_to"), &n, zone)).transpose()?;
            if let Some(finish) = finish_to {
                if reveal_to.is_none_or(|reveal| reveal == finish || reveal == to || zones[reveal].capacity.is_some()) || zones[finish].visibility != Visibility::Public || finish == i {
                    return Err(e(&join(&f, "finish_to"), "needs distinct public resolution and completion zones, separate from the damage zone"));
                }
            }
            let check_in = d.check_in.as_ref().map(|zone| zone_ref(file, join(&f, "check_in"), &n, zone)).transpose()?;
            if let Some(check) = check_in {
                if !d.triggers || reveal_to.is_none() || check == i || check == to || zones[check].visibility != Visibility::Owner
                    || zones[check].capacity.is_some() || !matches!(r.damage_batching, RawDamageBatching::Named(DamageBatching::PerPoint) | RawDamageBatching::Legacy(true)) {
                    return Err(e(&join(&f, "check_in"), "needs a separate unbounded owner-visible zone and per-point damage with taken-card reveals"));
                }
            }
            zones[i].damage = Some(DamageZone { to, triggers: d.triggers, check_in, reveal_to, finish_to, face_up_open: d.face_up_open });
            damage_zone = Some(i);
        }
    }
    let counters: Vec<CounterDef> = r
        .counters
        .iter()
        .map(|c| CounterDef { name: c.name.clone(), initial: c.initial, min: c.min, max: c.max })
        .collect();
    for (i, c) in counters.iter().enumerate() {
        bounded(file, format!("counters[{i}].initial"), c.initial)?;
        bounded(file, format!("counters[{i}].min"), c.min)?;
        if let Some(m) = c.max {
            bounded(file, format!("counters[{i}].max"), m)?;
            if m < c.min || c.initial > m || c.initial < c.min {
                return Err(e(&format!("counters[{i}]"), "initial/min/max are inconsistent"));
            }
        } else if c.initial < c.min {
            return Err(e(&format!("counters[{i}]"), "initial is below min"));
        }
    }
    let roles = Roles {
        library: zone_ref(file, "roles.library".into(), &n, &r.roles.library)?,
        hand: zone_ref(file, "roles.hand".into(), &n, &r.roles.hand)?,
        trash: zone_ref(file, "roles.trash".into(), &n, &r.roles.trash)?,
        board: zone_ref(file, "roles.board".into(), &n, &r.roles.board)?,
        primary_unit: match &r.roles.primary_unit {
            None => None,
            Some(z) => Some(zone_ref(file, "roles.primary_unit".into(), &n, z)?),
        },
        resource_deck: match &r.roles.resource_deck {
            None => None,
            Some(z) => Some(zone_ref(file, "roles.resource_deck".into(), &n, z)?),
        },
        support_zone: match &r.roles.support_zone {
            None => None,
            Some(z) => Some(zone_ref(file, "roles.support_zone".into(), &n, z)?),
        },
    };
    if let Some(sz) = roles.support_zone {
        if [roles.library, roles.hand, roles.trash, roles.board].contains(&sz) || Some(sz) == roles.primary_unit || Some(sz) == roles.resource_deck {
            return Err(e("roles.support_zone", "the support zone must be a zone of its own"));
        }
        if zones[sz].visibility != Visibility::Public || zones[sz].damage.is_some() {
            return Err(e("roles.support_zone", "the support zone must be public and cannot be the damage zone (its cards are units everyone sees)"));
        }
        if !zones[sz].restable {
            return Err(e("roles.support_zone", "the support zone must be restable (its cards may be tired by costs)"));
        }
    }
    if let Some(rz) = roles.resource_deck {
        if [roles.library, roles.hand, roles.trash, roles.board].contains(&rz) || Some(rz) == roles.primary_unit {
            return Err(e("roles.resource_deck", "the resource deck must be a zone of its own"));
        }
        if zones[rz].capacity.is_some() {
            return Err(e("roles.resource_deck", "the resource deck must not have a capacity"));
        }
        if zones[rz].damage.is_some() {
            return Err(e("roles.resource_deck", "the resource deck cannot be the damage zone"));
        }
    }
    let replace_on_play = match &r.replace_on_play {
        None => None,
        Some(z) => {
            let zi = zone_ref(file, "replace_on_play".into(), &n, z)?;
            if zi == roles.board || zones[zi].capacity.is_some() {
                return Err(e("replace_on_play", "the zone replaced units are sent to must differ from the board and have no capacity"));
            }
            if r.replace_zones.is_empty() && zones[roles.board].capacity.is_none() {
                return Err(e("replace_on_play", "needs a board zone with a `capacity` (the board limit)"));
            }
            Some(zi)
        }
    };
    let mut replace_zones: Vec<usize> = Vec::new();
    if r.replace_zones.is_empty() {
        replace_zones.push(roles.board);
    } else {
        if replace_on_play.is_none() {
            return Err(e("replace_zones", "needs `replace_on_play` (the zone replaced units are sent to)"));
        }
        for (i, z) in r.replace_zones.iter().enumerate() {
            let zi = zone_ref(file, format!("replace_zones[{i}]"), &n, z)?;
            if zones[zi].capacity.is_none() || zi == roles.library || zi == roles.hand || zi == roles.trash || Some(zi) == replace_on_play {
                return Err(e(&format!("replace_zones[{i}]"), "a replace zone needs a `capacity` and must be a play zone, not the library, hand, discard pile or replacement destination"));
            }
            if replace_zones.contains(&zi) {
                return Err(e(&format!("replace_zones[{i}]"), "zone listed twice"));
            }
            replace_zones.push(zi);
        }
    }
    if r.replace_silent && replace_on_play.is_none() {
        return Err(e("replace_silent", "needs `replace_on_play`"));
    }
    {
        let all = [("library", roles.library), ("hand", roles.hand), ("trash", roles.trash), ("board", roles.board)];
        for (i, (a, za)) in all.iter().enumerate() {
            for (b, zb) in &all[..i] {
                if za == zb {
                    return Err(e(&format!("roles.{a}"), &format!("roles `{b}` and `{a}` must be different zones (both are `{}`)", zones[*za].name)));
                }
            }
        }
    }
    if !zones[roles.board].restable {
        return Err(e("roles.board", "the board zone must be restable (attacking rests a card)"));
    }
    if let Some(lz) = roles.primary_unit {
        if [roles.library, roles.hand, roles.trash, roles.board].contains(&lz) {
            return Err(e("roles.primary_unit", "the primary unit zone must be a zone of its own"));
        }
        if zones[lz].visibility != Visibility::Public || !zones[lz].restable || zones[lz].capacity.is_some() {
            return Err(e("roles.primary_unit", "the primary unit zone must be public, restable and have no capacity (use `deck_rules.kind_limits` to allow one primary unit per deck)"));
        }
        if zones[lz].damage.is_some() {
            return Err(e("roles.primary_unit", "the primary unit zone cannot be the damage zone"));
        }
    }
    if !zones[roles.library].ordered {
        return Err(e("roles.library", "the library zone must be ordered"));
    }
    // The trash is where a card goes when its destination zone is full, so it must always have room;
    // the library is where the decks start, so it must hold a whole deck.
    for (role, zi) in [("trash", roles.trash), ("library", roles.library)] {
        if zones[zi].capacity.is_some() {
            return Err(e(&format!("roles.{role}"), &format!("the {role} zone `{}` must not have a capacity", zones[zi].name)));
        }
    }
    let mut kinds = Vec::new();
    for (i, k) in r.kinds.iter().enumerate() {
        let to = zone_ref(file, format!("kinds[{i}].play_to"), &n, &k.play_to)?;
        if k.enters_rested && !zones[to].restable {
            return Err(e(&format!("kinds[{i}].enters_rested"), "destination zone is not restable"));
        }
        let start_zone = match &k.start_zone {
            None => None,
            Some(z) => {
                let zi = zone_ref(file, format!("kinds[{i}].start_zone"), &n, z)?;
                if zones[zi].capacity.is_some() {
                    return Err(e(&format!("kinds[{i}].start_zone"), "a start zone must not have a capacity"));
                }
                Some(zi)
            }
        };
        kinds.push(KindDef { name: k.name.clone(), play_to: to, enters_rested: k.enters_rested, start_zone });
    }
    if r.deck_rules.min_size == 0 || r.deck_rules.min_size > r.deck_rules.max_size || r.deck_rules.max_copies == 0 {
        return Err(e("deck_rules", "need 0 < min_size <= max_size and max_copies > 0"));
    }
    let mut kind_limits = Vec::new();
    for (i, kl) in r.deck_rules.kind_limits.iter().enumerate() {
        let ki = kinds.iter().position(|k| k.name == kl.kind).ok_or_else(|| {
            PackError::new(file, format!("deck_rules.kind_limits[{i}].kind"), format!("unknown card kind `{}`", kl.kind))
        })?;
        if kl.min > kl.max || kl.max > MAX_DECK_SIZE {
            return Err(e(&format!("deck_rules.kind_limits[{i}]"), &format!("need min <= max <= {MAX_DECK_SIZE}")));
        }
        if kind_limits.iter().any(|l: &KindLimit| l.kind == ki) {
            return Err(e(&format!("deck_rules.kind_limits[{i}].kind"), "a kind may be listed only once"));
        }
        if kl.max_copies.is_some_and(|m| m == 0 || m > MAX_DECK_COPIES) {
            return Err(e(&format!("deck_rules.kind_limits[{i}].max_copies"), &format!("must be between 1 and {MAX_DECK_COPIES}")));
        }
        kind_limits.push(KindLimit { kind: ki, min: kl.min, max: kl.max, max_copies: kl.max_copies });
    }
    if r.deck_rules.max_size > MAX_DECK_SIZE {
        return Err(e("deck_rules.max_size", &format!("must be at most {MAX_DECK_SIZE}")));
    }
    if r.deck_rules.colors_match_primary_unit && roles.primary_unit.is_none() {
        return Err(e("deck_rules.colors_match_primary_unit", "needs a `roles.primary_unit` zone"));
    }
    if r.deck_rules.banned.len() > 100_000 {
        return Err(e("deck_rules.banned", "too many entries"));
    }
    if r.deck_rules.max_copies > MAX_DECK_COPIES {
        return Err(e("deck_rules.max_copies", &format!("must be at most {MAX_DECK_COPIES}")));
    }
    let mut setup = Vec::new();
    for (i, s) in r.setup.iter().enumerate() {
        setup.push(compile_step(file, &format!("setup[{i}]"), &n, &zones, s, true)?);
    }
    let mut actions = Vec::new();
    for (i, a) in r.actions.iter().enumerate() {
        let f = format!("actions[{i}]");
        actions.push(match a {
            RawAction::Play { name, from, pay, pay_rest, cost_stat } => ActionDef::Play {
                name: name.clone(),
                from: zone_ref(file, join(&f, "from"), &n, from)?,
                pay: compile_pay(file, &f, &n, &zones, pay, pay_rest)?,
                cost_stat: stat_ref(file, join(&f, "cost_stat"), &n, cost_stat)?,
            },
            RawAction::Activate { name } => ActionDef::Activate { name: name.clone() },
            RawAction::Attack { name, stat, target_counter, player_damage, player_defence, target_filter, attacker_filter, target_player, target_primary_unit, fresh_units_wait, battle } => {
                let hit = match (target_counter, player_damage) {
                    (Some(c), None) => PlayerHit::Counter(counter_ref(file, join(&f, "target_counter"), &n, c)?),
                    (None, Some(d)) => {
                        if damage_zone.is_none() {
                            return Err(e(&join(&f, "player_damage"), "needs a zone declared with `damage_zone`"));
                        }
                        if *d == 0 || *d > 1000 {
                            return Err(e(&join(&f, "player_damage"), "must be between 1 and 1000"));
                        }
                        PlayerHit::Damage(*d)
                    }
                    _ => return Err(e(&f, "an attack needs exactly one of `target_counter` and `player_damage`")),
                };
                if player_defence.is_some() && !matches!(hit, PlayerHit::Damage(_)) {
                    return Err(e(&join(&f, "player_defence"), "only used with `player_damage`"));
                }
                let defence = player_defence.unwrap_or(0);
                bounded(file, join(&f, "player_defence"), defence)?;
                let n_stats: Vec<String> = r.stats.iter().map(|s| s.name.clone()).collect();
                let filter_of = |field: &str, raw: &Option<RawFilter>| -> Result<Option<Filter>, PackError> {
                    match raw {
                        None => Ok(None),
                        Some(_) => {
                            let flt = compile_filter(file, &join(&f, field), &zones, &kinds, &n_stats, &n_flags, roles.board, raw.as_ref(), Side::Any)?;
                            no_source_filter(file, &join(&f, field), &flt)?;
                            if flt.zone != roles.board {
                                return Err(e(&join(&join(&f, field), "zone"), "an attack filter looks at the board; leave `zone` out"));
                            }
                            Ok(Some(flt))
                        }
                    }
                };
                let target_filter = filter_of("target_filter", target_filter)?;
                let attacker_filter = filter_of("attacker_filter", attacker_filter)?;
                if roles.primary_unit.is_some() && !matches!(hit, PlayerHit::Damage(_)) {
                    return Err(e(&join(&f, "player_damage"), "a ruleset with a primary unit zone needs `player_damage` on its attack (hitting a primary unit deals damage)"));
                }
                if target_primary_unit == &Some(true) && roles.primary_unit.is_none() {
                    return Err(e(&join(&f, "target_primary_unit"), "the ruleset has no `roles.primary_unit` zone"));
                }
                let mut rules = AttackRules { target_filter, attacker_filter, ..AttackRules::default() };
                if let Some(b) = target_player {
                    rules.target_player = *b;
                }
                if let Some(b) = target_primary_unit {
                    rules.target_primary_unit = *b;
                }
                if let Some(b) = fresh_units_wait {
                    rules.fresh_units_wait = *b;
                }
                if let Some(b) = battle {
                    if let Some(t) = b.on_tie {
                        rules.on_tie = match t {
                            RawTie::DestroyBoth => TieRule::DestroyBoth,
                            RawTie::DestroyNone => TieRule::DestroyNone,
                            RawTie::AttackerSurvives => TieRule::AttackerSurvives,
                            RawTie::DefenderSurvives => TieRule::DefenderSurvives,
                        };
                    }
                    if let Some(x) = b.attacker_destroyable {
                        rules.attacker_destroyable = x;
                    }
                    if let Some(x) = b.destroys {
                        rules.destroys = x;
                    }
                }
                ActionDef::Attack { name: name.clone(), stat: stat_ref(file, join(&f, "stat"), &n, stat)?, hit, defence, rules }
            }
            RawAction::Attach { name, pool, stat, bonus, max_per_unit, owner_turn_only, from_ready, returns_rested } => {
                bounded(file, join(&f, "bonus"), *bonus)?;
                if *max_per_unit == 0 || *max_per_unit > 1000 {
                    return Err(e(&join(&f, "max_per_unit"), "must be between 1 and 1000"));
                }
                let pz = zone_ref(file, join(&f, "pool"), &n, pool)?;
                if pz == roles.board || pz == roles.library {
                    return Err(e(&join(&f, "pool"), "the pool must be a zone other than the board and the library"));
                }
                if zones[pz].capacity.is_some() {
                    return Err(e(&join(&f, "pool"), "the pool zone must not have a capacity"));
                }
                if (*from_ready || *returns_rested) && !zones[pz].restable {
                    return Err(e(&join(&f, "pool"), "`from_ready` and `returns_rested` need a restable pool zone"));
                }
                ActionDef::Attach {
                    name: name.clone(),
                    pool: pz,
                    stat: stat_ref(file, join(&f, "stat"), &n, stat)?,
                    bonus: *bonus,
                    max_per_unit: *max_per_unit,
                    rules: AttachRules { owner_turn_only: *owner_turn_only, from_ready: *from_ready, returns_rested: *returns_rested },
                }
            }
        });
    }
    if actions.iter().filter(|a| matches!(a, ActionDef::Activate { .. })).count() > 1 {
        return Err(e("actions", "only one `activate` action is allowed"));
    }
    let mut attach: Option<usize> = None;
    for (i, a) in actions.iter().enumerate() {
        if matches!(a, ActionDef::Attach { .. }) {
            if attach.is_some() {
                return Err(e(&format!("actions[{i}]"), "only one attach action is allowed"));
            }
            attach = Some(i);
            if zones[roles.board].visibility != Visibility::Public {
                return Err(e("roles.board", "with an attach action the board zone must be public (attached cards are visible with their unit)"));
            }
        }
    }
    // A kind may not be played into the zone a play action takes it from: that would let
    // one card be played again and again within a turn.
    for a in &actions {
        if let ActionDef::Play { from, name, .. } = a {
            for (i, k) in kinds.iter().enumerate() {
                if k.play_to == *from {
                    return Err(e(
                        &format!("kinds[{i}].play_to"),
                        &format!("kind `{}` is played to `{}`, the zone that play action `{name}` plays from", k.name, zones[*from].name),
                    ));
                }
            }
        }
    }
    let n_stats: Vec<String> = r.stats.iter().map(|s| s.name.clone()).collect();
    // Names first: a nested window may name a parent declared after it.
    for (i, w) in r.windows.iter().enumerate() {
        let f = format!("windows[{i}]");
        if w.name.is_empty() || r.windows[..i].iter().any(|o| o.name == w.name) {
            return Err(e(&join(&f, "name"), "window names must be non-empty and unique"));
        }
        match (&w.after, &w.after_response_in) {
            (Some(_), Some(_)) => return Err(e(&f, "a window has either `after` (an action) or `after_response_in` (a parent window), not both")),
            (None, None) => return Err(e(&f, "a window needs `after` (an action) or `after_response_in` (a parent window)")),
            _ => {}
        }
        if w.nest_limit.is_some() && w.after_response_in.is_none() {
            return Err(e(&join(&f, "nest_limit"), "only a nested window (`after_response_in`) has a limit"));
        }
    }
    let wnames: Vec<&str> = r.windows.iter().map(|w| w.name.as_str()).collect();
    // The action each window belongs to: its own `after`, or the one of the window it nests in.
    let mut afters: Vec<usize> = Vec::new();
    for (i, w) in r.windows.iter().enumerate() {
        let f = format!("windows[{i}]");
        let mut cur = i;
        let mut hops = 0;
        let after = loop {
            let cw = &r.windows[cur];
            if let Some(a) = &cw.after {
                break find(anames.iter(), a).ok_or_else(|| PackError::new(file, join(&f, "after"), format!("unknown action `{a}`")))?;
            }
            let pname = cw.after_response_in.as_deref().unwrap_or("");
            let Some(pi) = find(wnames.iter(), pname) else {
                return Err(e(&join(&f, "after_response_in"), &format!("unknown window `{pname}`")));
            };
            if pi == cur {
                return Err(e(&join(&f, "after_response_in"), "a window cannot nest in itself"));
            }
            cur = pi;
            hops += 1;
            if hops > r.windows.len() {
                return Err(e(&join(&f, "after_response_in"), "windows nest in a cycle with no action to start it"));
            }
        };
        let _ = w;
        afters.push(after);
    }
    let mut windows: Vec<WindowDef> = Vec::new();
    for (i, w) in r.windows.iter().enumerate() {
        let f = format!("windows[{i}]");
        let after = afters[i];
        let nested = match &w.after_response_in {
            None => None,
            Some(pname) => {
                let limit = w.nest_limit.unwrap_or(1);
                if limit == 0 || limit > MAX_WINDOW_DEPTH {
                    return Err(e(&join(&f, "nest_limit"), &format!("must be between 1 and {MAX_WINDOW_DEPTH}")));
                }
                if matches!(w.responders, RawResponders::Defender) {
                    return Err(e(&join(&f, "responders"), "a nested window asks the opponents of the player who responded, or that player (`actor`); `defender` makes no sense here"));
                }
                Some(Nested { parent: find(wnames.iter(), pname.as_str()).unwrap_or(0), limit })
            }
        };
        windows.push(WindowDef {
            name: w.name.clone(),
            after,
            responders: match w.responders {
                RawResponders::Opponents => Responders::Opponents,
                RawResponders::Defender => Responders::Defender,
                RawResponders::Actor => Responders::Actor,
            },
            from: zone_ref(file, join(&f, "from"), &n, &w.from)?,
            pay: compile_pay(file, &f, &n, &zones, &w.pay, &w.pay_rest)?,
            cost_stat: stat_ref(file, join(&f, "cost_stat"), &n, &w.cost_stat)?,
            skip_if_unblockable: w.skip_if_unblockable,
            finish_if_battle_interrupted: w.finish_if_battle_interrupted,
            close_after_redirect: w.close_after_redirect,
            skip_if_only_pass: w.skip_if_only_pass,
            nested,
            redirect: match &w.redirect {
                None => None,
                Some(rd) => {
                    let rf = join(&f, "redirect");
                    if !matches!(actions[after], ActionDef::Attack { .. }) {
                        return Err(e(&rf, "a redirect needs a window after an attack action (there must be a target to change)"));
                    }
                    let filter =
                        compile_filter(file, &join(&rf, "filter"), &zones, &kinds, &n_stats, &n_flags, roles.board, rd.filter.as_ref(), Side::SelfSide)?;
                    no_source_filter(file, &join(&rf, "filter"), &filter)?;
                    if filter.side != Side::SelfSide {
                        return Err(e(&join(&rf, "filter.side"), "a redirect may only choose among the responder's own units (side `self`)"));
                    }
                    // the units that fight: the board zone and, if the ruleset has one, the leader zone (a card there may step in front of
                    // an attack too, rule 10-1-4)
                    if !filter.zones().all(|z| z == roles.board || Some(z) == roles.primary_unit) {
                        return Err(e(&join(&rf, "filter.zone"), "a redirect target must be on the board or in the primary unit zone"));
                    }
                    let limit = rd.limit.unwrap_or(1);
                    if limit == 0 || limit > MAX_REDIRECTS {
                        return Err(e(&join(&rf, "limit"), &format!("must be between 1 and {MAX_REDIRECTS}")));
                    }
                    if rd.rest && !filter.zones().all(|z| zones[z].restable) {
                        return Err(e(&join(&rf, "rest"), "a redirect target zone is not restable"));
                    }
                    Some(RedirectDef { filter, allow_current_board_target: rd.allow_current_board_target, rest: rd.rest, limit })
                }
            },
            counter: match &w.counter {
                None => None,
                Some(c) => {
                    let cf = join(&f, "counter");
                    let from = zone_ref(file, join(&cf, "from"), &n, &c.from)?;
                    let to = zone_ref(file, join(&cf, "to"), &n, &c.to)?;
                    if from == to {
                        return Err(e(&cf, "`from` and `to` must be different zones"));
                    }
                    if zones[from].visibility == Visibility::Hidden {
                        return Err(e(
                            &join(&cf, "from"),
                            &format!("the counter source zone `{}` is hidden from its owner; the options would show each card's bonus (give it visibility `owner` or `public`)", zones[from].name),
                        ));
                    }
                    Some(DiscardCounter {
                        from,
                        to,
                        stat: stat_ref(file, join(&cf, "stat"), &n, &c.stat)?,
                        second_stat: match &c.second_stat {
                            None => None,
                            Some(s2) => Some(stat_ref(file, join(&cf, "second_stat"), &n, s2)?),
                        },
                        unit_recipients: c.unit_recipients,
                    })
                }
            },
        });
    }
    let mut phases = Vec::new();
    let mut any_interactive = false;
    for (i, p) in r.phases.iter().enumerate() {
        let f = format!("phases[{i}]");
        let mut auto = Vec::new();
        for (j, s) in p.auto.iter().enumerate() {
            auto.push(compile_step(file, &format!("{f}.auto[{j}]"), &n, &zones, s, false)?);
        }
        let mut allow = Vec::new();
        for (j, a) in p.allow.iter().enumerate() {
            allow.push(find(anames.iter(), a).ok_or_else(|| {
                PackError::new(file, format!("{f}.allow[{j}]"), format!("unknown action `{a}`"))
            })?);
        }
        any_interactive |= !allow.is_empty();
        phases.push(Phase { name: p.name.clone(), auto, allow });
    }
    if phases.is_empty() || !any_interactive {
        return Err(e("phases", "need at least one phase, and at least one phase that allows an action"));
    }
    let mut loss = Vec::new();
    for (i, l) in r.end.loss.iter().enumerate() {
        bounded(file, format!("end.loss[{i}].at_or_below"), l.at_or_below)?;
        loss.push(LossCond {
            counter: counter_ref(file, format!("end.loss[{i}].counter"), &n, &l.counter)?,
            at_or_below: l.at_or_below,
        });
    }
    if r.end.turn_limit.turns == 0 {
        return Err(e("end.turn_limit.turns", "must be at least 1"));
    }
    if r.max_actions_per_turn == 0 || r.max_actions_per_turn > 100_000 {
        return Err(e("max_actions_per_turn", "must be between 1 and 100000"));
    }
    let tiebreak = match (&r.end.turn_limit.tiebreak_counter, &r.end.turn_limit.tiebreak_zone) {
        (Some(c), None) => Tiebreak::Counter(counter_ref(file, "end.turn_limit.tiebreak_counter".into(), &n, c)?),
        (None, Some(z)) => Tiebreak::ZoneSize(zone_ref(file, "end.turn_limit.tiebreak_zone".into(), &n, z)?),
        _ => return Err(e("end.turn_limit", "needs exactly one of `tiebreak_counter` and `tiebreak_zone`")),
    };
    let turn_limit = TurnLimit { turns: r.end.turn_limit.turns, tiebreak };
    let uses_return = setup.iter().chain(phases.iter().flat_map(|p| p.auto.iter())).any(|s| matches!(s, Step::ReturnAttached { .. }));
    if uses_return && attach.is_none() {
        return Err(e("phases", "the `return-attached` step needs an `attach` action in `actions`"));
    }
    let mut flags: Vec<FlagDef> = Vec::new();
    for (i, fl) in r.flags.iter().enumerate() {
        if fl.name.is_empty() || flags.iter().any(|o| o.name == fl.name) {
            return Err(e(&format!("flags[{i}].name"), "flag names must be non-empty and unique"));
        }
        flags.push(FlagDef {
            name: fl.name.clone(),
            meaning: match fl.meaning {
                RawMeaning::Haste => FlagMeaning::Haste,
                RawMeaning::Unblockable => FlagMeaning::Unblockable,
                RawMeaning::DoubleHit => FlagMeaning::DoubleHit,
                RawMeaning::DiscardDamageCards => FlagMeaning::DiscardDamageCards,
                RawMeaning::CannotAttack => FlagMeaning::CannotAttack,
                RawMeaning::CannotBlock => FlagMeaning::CannotBlock,
                RawMeaning::CannotBeDestroyedInBattle => FlagMeaning::CannotBeDestroyedInBattle,
                RawMeaning::CannotBeDestroyedByEffects => FlagMeaning::CannotBeDestroyedByEffects,
                RawMeaning::CannotBeTargeted => FlagMeaning::CannotBeTargeted,
                RawMeaning::HasteUnits => FlagMeaning::HasteUnits,
                RawMeaning::AttackAnyUnit => FlagMeaning::AttackAnyUnit,
                RawMeaning::Keyword => FlagMeaning::Keyword,
                RawMeaning::SkipRefresh => FlagMeaning::SkipRefresh,
                RawMeaning::CannotBeDestroyedByOpponentEffects => FlagMeaning::CannotBeDestroyedByOpponentEffects,
                RawMeaning::CannotLeaveByOpponentEffects => FlagMeaning::CannotLeaveByOpponentEffects,
                RawMeaning::CannotBeRested => FlagMeaning::CannotBeRested,
                RawMeaning::CannotBeRestedByOpponentEffects => FlagMeaning::CannotBeRestedByOpponentEffects,
                RawMeaning::EffectsNegated => FlagMeaning::EffectsNegated,
                RawMeaning::NoPlayByEffect => FlagMeaning::NoPlayByEffect,
                RawMeaning::Attribute => FlagMeaning::Attribute,
                RawMeaning::AttackCost | RawMeaning::AttackCostDiscard => FlagMeaning::AttackCost,
            },
            attribute: fl.attribute.clone(),
            amount: fl.amount,
            attack_cost: None,
        });
        if matches!(fl.meaning, RawMeaning::AttackCostDiscard) != fl.amount.is_some() || fl.amount.is_some_and(|a| !(1..=10).contains(&a)) {
            return Err(e(&format!("flags[{i}].amount"), "a flag with meaning `attack-cost-discard` names its `amount` (1 to 10 cards) and no other flag does"));
        }
        if matches!(fl.meaning, RawMeaning::AttackCost) != fl.cost.is_some() {
            return Err(e(&format!("flags[{i}].cost"), "only an `attack-cost` flag requires a `cost` object"));
        }
        if matches!(fl.meaning, RawMeaning::Attribute) != fl.attribute.is_some() || fl.attribute.as_deref() == Some("") {
            return Err(e(&format!("flags[{i}].attribute"), "a flag with meaning `attribute` names its `attribute` (and no other flag does)"));
        }
    }
    let mut turn_rules = Vec::new();
    for (i, t) in r.turn_rules.iter().enumerate() {
        let f = format!("turn_rules[{i}]");
        let seat = match &t.seat {
            RawSeatSel::Seat(x) if *x < r.players as usize => SeatSel::Seat(*x),
            RawSeatSel::Seat(_) => return Err(e(&join(&f, "seat"), "no such seat")),
            RawSeatSel::Named(nm) => match nm.as_str() {
                "first-player" => SeatSel::FirstPlayer,
                "not-first-player" => SeatSel::NotFirstPlayer,
                "all" => SeatSel::All,
                _ => return Err(e(&join(&f, "seat"), "expected a seat number, `first-player`, `not-first-player` or `all`")),
            },
        };
        if t.turn > 1_000_000 {
            return Err(e(&join(&f, "turn"), "too large"));
        }
        if !t.no_draw && !t.no_attack {
            return Err(e(&f, "a turn rule must set `no_draw` or `no_attack`"));
        }
        turn_rules.push(TurnRule { seat, turn: t.turn, no_draw: t.no_draw, no_attack: t.no_attack });
    }
    if setup.iter().any(|s| matches!(s, Step::FillDamage { .. })) && damage_zone.is_none() {
        return Err(e("setup", "the `fill-damage` step needs a zone declared with `damage_zone`"));
    }
    if setup.iter().any(|s| matches!(s, Step::FillDamage { fill: BufferFill::PrimaryUnitStat(_) })) && roles.primary_unit.is_none() {
        return Err(e("setup", "the `stat` form of `fill-damage` needs a `roles.primary_unit` zone"));
    }
    if setup.iter().filter(|s| matches!(s, Step::FirstPlayer { .. })).count() > 1 {
        return Err(e("setup", "only one `first-player` step is allowed"));
    }
    if setup.iter().filter(|s| matches!(s, Step::StartEffects)).count() > 1 {
        return Err(e("setup", "only one `start-effects` step is allowed"));
    }
    if let Some(at) = setup.iter().position(|s| matches!(s, Step::StartEffects)) {
        if !setup[..at].iter().any(|s| matches!(s, Step::FirstPlayer { .. })) || roles.primary_unit.is_none() {
            return Err(e("setup", "`start-effects` comes after the `first-player` step and needs a `roles.primary_unit` zone"));
        }
    }
    if setup.iter().filter(|s| matches!(s, Step::Mulligan)).count() > 1 {
        return Err(e("setup", "only one `mulligan` step is allowed (each player may mulligan once)"));
    }
    let mut ruleset = Ruleset {
        id: r.id,
        version: r.version,
        players: r.players as usize,
        opponents: match r.opponents {
            None | Some(RawOpponents::AllOthers) => OpponentRule::AllOthers,
            Some(RawOpponents::NextSeat) => OpponentRule::NextSeat,
        },
        stats: r.stats.iter().map(|s| s.name.clone()).collect(),
        stat_mins: r.stats.iter().map(|s| s.min).collect(),
        stat_highest: r.stats.iter().map(|s| s.highest).collect(),
        stat_fixed_zero: r.stats.iter().map(|s| s.fixed_zero).collect(),
        max_actions_per_turn: r.max_actions_per_turn,
        zones,
        counters,
        roles,
        kinds,
        deck_rules: DeckRules {
            min_size: r.deck_rules.min_size,
            max_size: r.deck_rules.max_size,
            max_copies: r.deck_rules.max_copies,
            kind_limits,
            colors_match_primary_unit: r.deck_rules.colors_match_primary_unit,
            copies_by_name: r.deck_rules.copies_by_name,
            banned: r.deck_rules.banned.clone(),
            default_format: r.deck_rules.default_format.clone(),
        },
        setup,
        phases,
        fixed_point_conditions: r.fixed_point_conditions,
        order_phase_expiries: r.order_phase_expiries,
        shuffle_start_effect_decks: r.shuffle_start_effect_decks,
        actions,
        windows,
        loss,
        turn_limit,
        trigger_order: match r.trigger_order {
            None | Some(RawTriggerOrder::Fixed) => TriggerOrder::Fixed,
            Some(RawTriggerOrder::Choose) => TriggerOrder::Choose,
        },
        trigger_priority: match r.trigger_priority.as_deref() {
            None | Some("fixed") => TriggerPriority::Fixed,
            Some("turn-player-first") => TriggerPriority::TurnPlayerFirst,
            Some(other) => return Err(e("trigger_priority", &format!("unknown value `{other}` (use `fixed` or `turn-player-first`)"))),
        },
        attach,
        damage_zone,
        flags,
        turn_rules,
        secret_decks: matches!(r.deck_lists, Some(RawDeckLists::Secret)),
        deck_out: match r.end.deck_out {
            RawDeckOut::Lose | RawDeckOut::OnDraw => DeckOutRule::OnDraw,
            RawDeckOut::OnEmpty => DeckOutRule::OnEmpty,
        },
        last_damage: match r.end.last_damage {
            RawLastDamage::Lose => LastDamage::Lose,
            RawLastDamage::SurviveOnLast => LastDamage::SurviveOnLast,
        },
        replace_on_play,
        replace_zones,
        replace_silent: r.replace_silent,
        select_protected: r.select_protected,
        select_before_resolving: r.select_before_resolving,
        reveal_secret_moves: r.reveal_secret_moves,
        reveal_ordered_hand_moves: r.reveal_ordered_hand_moves,
        reveal_ends_with_effect: r.reveal_ends_with_effect,
        scoped_reveals: r.scoped_reveals,
        reveal_ends_with_cost: r.reveal_ends_with_cost,
        self_move_trigger_public_destination: r.self_move_trigger_public_destination,
        may_choose_none_from_hidden: r.may_choose_none_from_hidden.unwrap_or(true),
        wait_for_effect: r.wait_for_effect,
        resolve_battle_in_steps: r.resolve_battle_in_steps,
        damage_batching: r.damage_batching.into(),
        dealer_reactions_before_taken: r.dealer_reactions_before_taken,
        max_effect_steps: match r.end.max_effect_steps {
            None => DEFAULT_MAX_EFFECT_STEPS,
            Some(0) => return Err(e("end.max_effect_steps", "must be at least 1")),
            Some(n) => n,
        },
    };
    for (index, flag) in r.flags.iter().enumerate() {
        if let Some(cost) = &flag.cost {
            let names = Names {
                players: ruleset.players,
                zones: ruleset.zones.iter().map(|zone| zone.name.as_str()).collect(),
                counters: ruleset.counters.iter().map(|counter| counter.name.as_str()).collect(),
                stats: ruleset.stats.iter().map(String::as_str).collect(),
            };
            let cost = compile_cost(file, &format!("flags[{index}]"), &ruleset, &names, cost)?;
            ruleset.flags[index].attack_cost = Some(cost);
        }
    }
    Ok(ruleset)
}

// ---------------------------------------------------------------- cards

fn parse_condition(file: &str, f: &str, rs: &Ruleset, v: &Value) -> Result<Result<Cond, String>, PackError> {
    let Some(map) = v.as_object() else {
        return Err(PackError::new(file, f, "a condition must be an object"));
    };
    let Some(name) = map.get("cond").and_then(|x| x.as_str()) else {
        return Err(PackError::new(file, join(f, "cond"), "missing condition name"));
    };
    let mut rest: Map<String, Value> = map.clone();
    rest.remove("cond");
    let names = Names {
        players: rs.players,
        zones: rs.zones.iter().map(|z| z.name.as_str()).collect(),
        counters: rs.counters.iter().map(|z| z.name.as_str()).collect(),
        stats: rs.stats.iter().map(|z| z.as_str()).collect(),
    };
    Ok(Ok(match name {
        "counter" => {
            let p: PCondCounter = from_value(file, f, Value::Object(rest))?;
            bounded(file, join(f, "value"), p.value)?;
            Cond::Counter {
                counter: counter_ref(file, join(f, "counter"), &names, &p.counter)?,
                op: p.op.into(),
                value: p.value,
                who: p.who.map(Who::from).unwrap_or(Who::SelfPlayer),
            }
        }
        "zone-count" => {
            let p: PCondZone = from_value(file, f, Value::Object(rest))?;
            bounded(file, join(f, "value"), p.value)?;
            Cond::ZoneCount {
                zone: zone_ref(file, join(f, "zone"), &names, &p.zone)?,
                op: p.op.into(),
                value: p.value,
                who: p.who.map(Who::from).unwrap_or(Who::SelfPlayer),
            }
        }
        "turn" => {
            let p: PCondTurn = from_value(file, f, Value::Object(rest))?;
            Cond::Turn { mine: matches!(p.whose, RawWhose::Yours) }
        }
        "count" => {
            let p: PCondCount = from_value(file, f, Value::Object(rest))?;
            bounded(file, join(f, "value"), p.value)?;
            let fnames = flag_names(rs);
            let filter = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, Some(&p.filter), Side::SelfSide)?;
            Cond::Count { filter, op: p.op.into(), value: p.value }
        }
        "played-this-turn" => {
            if !rest.is_empty() {
                return Err(PackError::new(file, f, "`played-this-turn` takes no fields"));
            }
            Cond::PlayedThisTurn
        }
        "rested" => {
            let p: PCondRested = from_value(file, f, Value::Object(rest))?;
            Cond::Rested { rested: p.is.unwrap_or(true) }
        }
        "attached" => {
            let p: PCondAttached = from_value(file, f, Value::Object(rest))?;
            bounded(file, join(f, "value"), p.value)?;
            Cond::Attached { op: p.op.into(), value: p.value }
        }
        "compare" => {
            let p: PCondCompare = from_value(file, f, Value::Object(rest))?;
            let fnames = flag_names(rs);
            let left = compile_amount(file, &join(f, "left"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, &p.left)?;
            let right = compile_amount(file, &join(f, "right"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, &p.right)?;
            Cond::Compare { left, op: p.op.into(), right }
        }
        "that-card-in-play" => {
            match (rest.len(), rest.get("is").map(|v| v.as_bool())) {
                (0, _) | (1, Some(Some(true))) => Cond::ThatCardInPlay,
                (1, Some(Some(false))) => Cond::ThatCardGone,
                _ => return Err(PackError::new(file, f, "`that-card-in-play` takes only `is` (true or false)")),
            }
        }
        "that-card-number" => {
            let p: PCondThatCardNumber = from_value(file, f, Value::Object(rest))?;
            let names = Names { players: rs.players, zones: vec![], counters: vec![], stats: rs.stats.iter().map(|z| z.as_str()).collect() };
            Cond::ThatCardNumber { stat: stat_ref(file, join(f, "stat"), &names, &p.stat)? }
        }
        "that-card-in-zone" => {
            let p: PCondThatCardZone = from_value(file, f, Value::Object(rest))?;
            let zone = find(rs.zones.iter().map(|zone| zone.name.as_str()), &p.zone)
                .ok_or_else(|| PackError::new(file, join(f, "zone"), format!("unknown zone `{}`", p.zone)))?;
            Cond::ThatCardInZone { zone }
        }
        "that-card" => {
            let p: PCondThatCard = from_value(file, f, Value::Object(rest))?;
            let fnames = flag_names(rs);
            let filter = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, Some(&p.filter), Side::SelfSide)?;
            no_source_filter(file, &join(f, "filter"), &filter)?;
            if filter.rested.is_some() || filter.attached.is_some() || filter.face_up.is_some() {
                return Err(PackError::new(file, join(f, "filter"), "a `that-card` test reads printed data: leave out `rested`, `attached` and `face_up`"));
            }
            Cond::ThatCard(filter)
        }
        "this-turn" => {
            let p: PCondThisTurn = from_value(file, f, Value::Object(rest))?;
            let kind = match p.event.as_str() {
                "activated" => MarkKind::Activated,
                "destroyed" | "ko" => MarkKind::Destroyed,
                "battled" => MarkKind::Battled,
                "hand-trashed" => MarkKind::HandTrashed,
                o => return Err(PackError::new(file, join(f, "event"), format!("`{o}`: the events of the turn are `activated`, `ko`, `battled` and `hand-trashed`"))),
            };
            if p.filter.zone.is_some() || !p.filter.zones.is_empty() || p.filter.rested.is_some() || p.filter.attached.is_some() || p.filter.face_up.is_some() {
                return Err(PackError::new(file, join(f, "filter"), "a `this-turn` filter reads printed data: leave out `zone`, `zones`, `rested`, `attached` and `face_up`"));
            }
            let fnames = flag_names(rs);
            let filter = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, Some(&p.filter), Side::SelfSide)?;
            no_source_filter(file, &join(f, "filter"), &filter)?;
            if filter.that_card.is_some() || !filter.attached_vs.is_empty() || !filter.stats.is_empty() || !filter.stat_vs.is_empty() {
                return Err(PackError::new(file, join(f, "filter"), "a `this-turn` filter reads printed data (`base_stats`, kinds, words)"));
            }
            Cond::ThisTurn { kind, filter }
        }
        "own-turn-number" => {
            let p: PCondAttached = from_value(file, f, Value::Object(rest))?;
            bounded(file, join(f, "value"), p.value)?;
            Cond::OwnTurnNumber { op: p.op.into(), value: p.value }
        }
        "attack-target" => {
            let p: PCondThatCard = from_value(file, f, Value::Object(rest))?;
            let fnames = flag_names(rs);
            let filter = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, Some(&p.filter), Side::Opponent)?;
            no_source_filter(file, &join(f, "filter"), &filter)?;
            Cond::AttackTarget(filter)
        }
        "any" => {
            let p: PCondAny = from_value(file, f, Value::Object(rest))?;
            if p.of.len() < 2 || p.of.len() > 8 {
                return Err(PackError::new(file, join(f, "of"), "list 2 to 8 alternatives (each a list of conditions that must all hold)"));
            }
            let mut alts = Vec::new();
            for (i, list) in p.of.iter().enumerate() {
                if list.is_empty() {
                    return Err(PackError::new(file, format!("{}[{i}]", join(f, "of")), "an alternative needs at least one condition"));
                }
                let mut all = Vec::new();
                for (j, c) in list.iter().enumerate() {
                    match parse_condition(file, &format!("{}[{i}][{j}]", join(f, "of")), rs, c)? {
                        Ok(condition) if condition.uses_chosen_card() => return Err(PackError::new(file, format!("{}[{i}][{j}]", join(f, "of")), "`that-card` is only allowed in a `check` block")),
                        Ok(Cond::AttackTarget(_)) => return Err(PackError::new(file, format!("{}[{i}][{j}]", join(f, "of")), "`attack-target` is not allowed inside `any`")),
                        Ok(c) => all.push(c),
                        Err(n) => return Ok(Err(n)),
                    }
                }
                alts.push(all);
            }
            Cond::Any(alts)
        }
        other => return Ok(Err(format!("condition:{other}"))),
    }))
}

fn compile_selector(
    file: &str,
    f: &str,
    rs: &Ruleset,
    filter: Option<&RawFilter>,
    chooser: Option<RawChooser>,
    pick: Option<&RawPick>,
    default_side: Side,
) -> Result<Selector, PackError> {
    let zones: Vec<ZoneDef> = rs.zones.clone();
    let fnames = flag_names(rs);
    let filter = compile_filter(file, &join(f, "filter"), &zones, &rs.kinds, &rs.stats, &fnames, rs.roles.board, filter, default_side)?;
    let chooser = match chooser {
        None | Some(RawChooser::SelfPlayer) => Chooser::SelfPlayer,
        Some(RawChooser::Opponent) => Chooser::Opponent,
        Some(RawChooser::Random) => Chooser::Random,
        Some(RawChooser::All) => Chooser::All,
    };
    let pick = match pick {
        None => None,
        Some(p) => {
            if p.max == 0 || p.max > MAX_PICKS || p.min > p.max {
                return Err(PackError::new(file, join(f, "pick"), format!("need 0 <= min <= max and 1 <= max <= {MAX_PICKS}")));
            }
            if !matches!(chooser, Chooser::SelfPlayer | Chooser::Opponent) {
                return Err(PackError::new(file, join(f, "pick"), "picking several cards needs a chooser who decides: `self` or `opponent`"));
            }
            let total = match &p.total {
                None => None,
                Some(t) => {
                    let si = rs.stats.iter().position(|s| *s == t.stat).ok_or_else(|| PackError::new(file, join(&join(f, "pick"), "total"), format!("unknown stat `{}`", t.stat)))?;
                    bounded(file, join(&join(f, "pick"), "total"), t.max)?;
                    // `min` equal to `max` (a "fill" pick): no card is left unpicked while one still fits (open question 67)
                    if p.count || (p.min > 0 && p.min != p.max) {
                        return Err(PackError::new(file, join(f, "pick"), "a pick with a total is \"up to\" (min 0) or fills the total (min equal to max) and keeps its running total as the effect's number (no `count`)"));
                    }
                    Some((si, t.max))
                }
            };
            Some(Pick { min: p.min, max: p.max, count: p.count, distinct: p.distinct_names, distinct_kinds: p.distinct_kinds, total })
        }
    };
    let sel = Selector { filter, chooser, pick };
    // a test against "that card" is read before the step picks (one card at most: a second pick would test the first)
    if sel.filter.that_card.is_some() && (sel.pick.is_some_and(|k| k.max > 1) || sel.chooser == Chooser::All) {
        return Err(PackError::new(file, join(&join(f, "filter"), "that_card"), "a selector tested against \"that card\" picks at most one card"));
    }
    // A pick offers the cards' ids, so the chooser must be able to see them.
    if sel.pick.is_some() {
        check_chooser_sees(file, f, rs, &sel)?;
    }
    Ok(sel)
}

/// A chooser can only be offered cards they may see: a hidden zone only through a pick (which shows a player the ids of
/// their own cards) or with chooser `random` or `all`; a zone only its owner sees needs its owner as the chooser (side `self` with chooser `self`, or side `opponent` with chooser `opponent`).
fn check_chooser_sees(file: &str, f: &str, rs: &Ruleset, sel: &Selector) -> Result<(), PackError> {
    for z in sel.filter.zones() {
        let ok = match sel.chooser {
            Chooser::Random | Chooser::All => true,
            Chooser::SelfPlayer | Chooser::Opponent => match rs.zones[z].visibility {
                Visibility::Public => true,
                // the chooser is the owner of the zone: your own cards chosen by you, or the opponent's chosen by the opponent
                Visibility::Owner => own_chooser(sel),
                Visibility::Hidden => sel.pick.is_some() && own_chooser(sel),
            },
        };
        if !ok {
            return Err(PackError::new(
                file,
                join(f, "chooser"),
                format!("the chooser could not see the cards of zone `{}`: use a public zone, your own zone with side `self`, or chooser `random` or `all`", rs.zones[z].name),
            ));
        }
    }
    Ok(())
}

/// Does the selector's chooser own the cards it reaches (side `self` chosen by `self`, side `opponent` chosen by `opponent`)?
fn own_chooser(sel: &Selector) -> bool {
    (sel.filter.side == Side::SelfSide && sel.chooser == Chooser::SelfPlayer) || (sel.filter.side == Side::Opponent && sel.chooser == Chooser::Opponent)
}

/// The most cards an "up to N" selector may pick.
pub const MAX_PICKS: u32 = 60;

/// The most cards a look at the top may take.
pub const MAX_TAKE: u32 = 8;
/// The most cards a look-top block may take to play ("play up to 2 ...").
pub const MAX_PLAY_TAKE: u32 = 3;

fn flag_names(rs: &Ruleset) -> Vec<String> {
    rs.flags.iter().map(|f| f.name.clone()).collect()
}

/// Compile a list of actions into `actions`. `draw-discard` becomes two blocks; `choose` (not inside another `choose`) is
/// flattened: a `Choose` block with the start of each option, each option's blocks, and a `Jump` past the later options at the
/// end of every option but the last.
#[allow(clippy::too_many_arguments)]
fn push_actions(file: &str, ef: &str, rs: &Ruleset, trigger: Trigger, list: &[Value], actions: &mut Vec<Block>, needs: &mut Vec<String>, nested: bool) -> Result<(), PackError> {
    for (j, a) in list.iter().enumerate() {
        let af = format!("{ef}.actions[{j}]");
        // `draw-discard` is shorthand for a draw followed by a discard.
        if a.get("block").and_then(|x| x.as_str()) == Some("draw-discard") {
            let mut rest: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
            rest.remove("block");
            let p: PDrawDiscard = from_value(file, &af, Value::Object(rest))?;
            if p.draw == 0 || p.discard == 0 || p.draw > 1000 || p.discard > 1000 {
                return Err(PackError::new(file, &af, "`draw` and `discard` must each be between 1 and 1000"));
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            actions.push(Block::Draw { count: p.draw, who, up_to: false, amount: None });
            actions.push(Block::Discard { count: p.discard, who, random: false, amount: None });
            continue;
        }
        if a.get("block").and_then(|x| x.as_str()) == Some("delayed") {
            // "At the end of this turn, ...": `Delayed`, the blocks, `Stop` (rule 6-6-1-2).
            let mut rest: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
            rest.remove("block");
            let p: PDelayed = from_value(file, &af, Value::Object(rest))?;
            if p.actions.is_empty() {
                return Err(PackError::new(file, join(&af, "actions"), "needs at least one action"));
            }
            let when = match (p.at.as_str(), p.whose.as_deref()) {
                ("end-of-turn", None) => DelayedAt::EndOfTurn,
                ("end-of-battle", None) => {
                    if !rs.resolve_battle_in_steps {
                        return Err(PackError::new(file, join(&af, "at"), "`end-of-battle` needs the ruleset's `battle_end_steps`"));
                    }
                    DelayedAt::EndOfBattle
                }
                ("start-of-main-phase", Some("self")) => DelayedAt::MainStart(Who::SelfPlayer),
                ("start-of-main-phase", Some("opponent")) if rs.players == 2 => DelayedAt::MainStart(Who::Opponent),
                ("start-of-main-phase", _) => return Err(PackError::new(file, join(&af, "whose"), "`start-of-main-phase` needs `whose`: `self` or (with two players) `opponent`")),
                (other, _) => return Err(PackError::new(file, join(&af, "at"), format!("`{other}`: use `end-of-turn`, `end-of-battle` or `start-of-main-phase`"))),
            };
            if p.actions.iter().any(|x| x.get("block").and_then(|b| b.as_str()) == Some("delayed")) {
                return Err(PackError::new(file, join(&af, "actions"), "a `delayed` block cannot hold another `delayed` block"));
            }
            let at = actions.len();
            actions.push(Block::Delayed { end: 0, at: when });
            push_actions(file, &format!("{af}.actions"), rs, trigger, &p.actions, actions, needs, nested)?;
            actions.push(Block::Stop);
            let end = actions.len();
            actions[at] = Block::Delayed { end, at: when };
            continue;
        }
        if a.get("block").and_then(|x| x.as_str()) == Some("may") {
            // "You may ...": `May`, the optional blocks (a no goes on after them).
            let mut rest: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
            rest.remove("block");
            let p: PMay = from_value(file, &af, Value::Object(rest))?;
            if p.actions.is_empty() {
                return Err(PackError::new(file, join(&af, "actions"), "needs at least one action"));
            }
            let opponent = match p.chooser.as_deref() {
                None | Some("self") => false,
                Some("opponent") if rs.players == 2 => true,
                Some(o) => return Err(PackError::new(file, join(&af, "chooser"), format!("`{o}`: the chooser of a `may` is `self` or (with two players) `opponent`"))),
            };
            let mut conditions = Vec::new();
            for (k, c) in p.conditions.iter().enumerate() {
                match parse_condition(file, &format!("{af}.conditions[{k}]"), rs, c)? {
                    Ok(c) => conditions.push(c),
                    Err(n) => {
                        if !needs.contains(&n) {
                            needs.push(n)
                        }
                    }
                }
            }
            let at = actions.len();
            actions.push(Block::May { end: 0, opponent, conditions: Vec::new() });
            push_actions(file, &format!("{af}.actions"), rs, trigger, &p.actions, actions, needs, nested)?;
            if p.otherwise.is_empty() {
                let end = actions.len();
                actions[at] = Block::May { end, opponent, conditions };
            } else {
                let jump = actions.len();
                actions.push(Block::Jump { to: 0 });
                let else_at = actions.len();
                push_actions(file, &format!("{af}.else"), rs, trigger, &p.otherwise, actions, needs, nested)?;
                let end = actions.len();
                actions[jump] = Block::Jump { to: end };
                actions[at] = Block::May { end: else_at, opponent, conditions };
            }
            continue;
        }
        if a.get("block").and_then(|x| x.as_str()) == Some("if") {
            // "... if <condition>. Then, ...": `If`, the blocks, (`Jump` past the `else` blocks, the `else` blocks); the effect goes on
            // after them either way
            let mut rest: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
            rest.remove("block");
            let p: PIf = from_value(file, &af, Value::Object(rest))?;
            if p.actions.is_empty() || p.conditions.is_empty() {
                return Err(PackError::new(file, &af, "an `if` needs at least one condition and one action"));
            }
            let mut conditions = Vec::new();
            for (k, c) in p.conditions.iter().enumerate() {
                match parse_condition(file, &format!("{af}.conditions[{k}]"), rs, c)? {
                    Ok(c) => conditions.push(c),
                    Err(n) => {
                        if !needs.contains(&n) {
                            needs.push(n)
                        }
                    }
                }
            }
            let at = actions.len();
            actions.push(Block::If { conditions: Vec::new(), end: 0 });
            push_actions(file, &format!("{af}.actions"), rs, trigger, &p.actions, actions, needs, nested)?;
            if p.otherwise.is_empty() {
                let end = actions.len();
                actions[at] = Block::If { conditions, end };
            } else {
                let jump = actions.len();
                actions.push(Block::Jump { to: 0 });
                let else_at = actions.len();
                push_actions(file, &format!("{af}.else"), rs, trigger, &p.otherwise, actions, needs, nested)?;
                let end = actions.len();
                actions[jump] = Block::Jump { to: end };
                actions[at] = Block::If { conditions, end: else_at };
            }
            continue;
        }
        if a.get("block").and_then(|x| x.as_str()) == Some("choose") {
            if nested {
                return Err(PackError::new(file, join(&af, "block"), "a `choose` cannot be inside another `choose`"));
            }
            let mut rest: Map<String, Value> = a.as_object().cloned().unwrap_or_default();
            rest.remove("block");
            let p: PChoose = from_value(file, &af, Value::Object(rest))?;
            if p.options.len() < 2 || p.options.len() > 8 {
                return Err(PackError::new(file, join(&af, "options"), "needs 2 to 8 options"));
            }
            let opponent = match p.chooser.as_deref() {
                None | Some("self") => false,
                Some("opponent") => true,
                Some(o) => return Err(PackError::new(file, join(&af, "chooser"), format!("`{o}`: the chooser of a `choose` is `self` or `opponent`"))),
            };
            let at = actions.len();
            actions.push(Block::Choose { modes: Vec::new(), opponent });
            let mut starts = Vec::new();
            let mut jumps = Vec::new();
            for (k, opt) in p.options.iter().enumerate() {
                if opt.is_empty() {
                    return Err(PackError::new(file, format!("{af}.options[{k}]"), "an option needs at least one action"));
                }
                starts.push(actions.len());
                push_actions(file, &format!("{af}.options[{k}]"), rs, trigger, opt, actions, needs, true)?;
                if k + 1 < p.options.len() {
                    jumps.push(actions.len());
                    actions.push(Block::Jump { to: 0 });
                }
            }
            let end = actions.len();
            for i in jumps {
                actions[i] = Block::Jump { to: end };
            }
            actions[at] = Block::Choose { modes: starts, opponent };
            continue;
        }
        match parse_block(file, &af, rs, a)? {
            Ok(b) => {
                if matches!(b, Block::CancelAction) && trigger != Trigger::OnResponse {
                    return Err(PackError::new(
                        file,
                        join(&af, "block"),
                        "`cancel-action` is only allowed in an `on-response` effect (there is nothing to cancel anywhere else)",
                    ));
                }
                actions.push(b)
            }
            Err(n) => {
                if !needs.contains(&n) {
                    needs.push(n)
                }
            }
        }
    }
    if actions.len() > 10_000 {
        return Err(PackError::new(file, ef, "too many actions"));
    }
    Ok(())
}

/// A block's count: a whole number above 0 (`count`), or an amount read when the block starts (`amount`, then `count` is left out).
fn count_amount(file: &str, f: &str, rs: &Ruleset, count: u32, amount: Option<&Value>, up_to: bool) -> Result<Option<Amount>, PackError> {
    match amount {
        None => {
            if count == 0 {
                return Err(PackError::new(file, join(f, "count"), "must be greater than 0"));
            }
            Ok(None)
        }
        Some(v) => {
            if count != 0 || up_to {
                return Err(PackError::new(file, join(f, "amount"), "an `amount` takes the place of `count` and goes without `up_to`"));
            }
            Ok(Some(compile_amount(file, &join(f, "amount"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, v)?))
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PSetNumber {
    amount: Value,
}

/// `up_to` asks one player how many: `who` must name one player (`self`, `opponent` or `next`).
fn up_to_who(file: &str, f: &str, up_to: bool, who: Who) -> Result<(), PackError> {
    if up_to && who == Who::EachPlayer {
        return Err(PackError::new(file, join(f, "up_to"), "`up_to` asks one player how many: use `who` self, opponent or next"));
    }
    Ok(())
}

/// The parts of a cost written in a card file (one per field), in the order they are paid; `either` is read by the caller.
fn compile_cost(file: &str, ef: &str, rs: &Ruleset, names: &Names, c: &RawCost) -> Result<Cost, PackError> {
    let mut parts = cost_parts(file, ef, rs, names, c)?;
    if !c.either.is_empty() {
        // "A or B": the player pays one of the alternatives (each one part; only those that can be paid are offered)
        if c.either.len() < 2 || c.either.len() > 4 {
            return Err(PackError::new(file, join(ef, "cost.either"), "list 2 to 4 alternatives"));
        }
        let mut alts = Vec::new();
        for (k, alt) in c.either.iter().enumerate() {
            let af = format!("{ef}.cost.either[{k}]");
            if !alt.either.is_empty() {
                return Err(PackError::new(file, &af, "an alternative is one part (no `either` inside)"));
            }
            let mut v = cost_parts(file, &af, rs, names, alt)?;
            if v.len() != 1 || matches!(v[0], Cost::Choose { order: true, .. }) {
                return Err(PackError::new(file, &af, "an alternative is exactly one part (not an ordered move)"));
            }
            alts.push(v.remove(0));
        }
        parts.push(Cost::Either(alts));
    }
    if parts.iter().filter(|p| p.asks()).count() > 8 {
        return Err(PackError::new(file, join(ef, "cost"), "at most 8 parts that ask questions"));
    }
    // Parts that ask nothing are paid first (in this order), then the parts that ask: the discard, the `choose`
    // parts in their order, then the damage-zone part.
    match parts.len() {
        0 => Err(PackError::new(file, join(ef, "cost"), "a cost needs a part: `counter`, `rest`, `discard`, `tire_self`, `return_attached`, `return_resources`, `move_self`, `choose`, `buffer_cards`, `mill`, `return_active_resources`, `turn_buffer` or `return_chosen`")),
        1 => Ok(parts.remove(0)),
        _ => Ok(Cost::Multi(parts)),
    }
}

fn cost_parts(file: &str, ef: &str, rs: &Ruleset, names: &Names, c: &RawCost) -> Result<Vec<Cost>, PackError> {
    let ef = ef.to_string();
    let names = names;
    let mut parts: Vec<Cost> = Vec::new();
    match (&c.counter, &c.rest, c.amount) {
        (None, None, None) => {}
        (Some(_), Some(_), _) => return Err(PackError::new(file, join(&ef, "cost"), "a cost pays a `counter` or tires a `rest` zone, not both (list the other parts separately)")),
        (_, _, None) => return Err(PackError::new(file, join(&ef, "cost.amount"), "`counter` and `rest` need an `amount`")),
        (None, None, Some(_)) => return Err(PackError::new(file, join(&ef, "cost.amount"), "an `amount` goes with `counter` or `rest`")),
        (Some(k), None, Some(amount)) => {
            if amount <= 0 {
                return Err(PackError::new(file, join(&ef, "cost.amount"), "must be greater than 0"));
            }
            bounded(file, join(&ef, "cost.amount"), amount)?;
            parts.push(Cost::Counter { counter: counter_ref(file, join(&ef, "cost.counter"), &names, k)?, amount });
        }
        (None, Some(z), Some(amount)) => {
            if amount <= 0 {
                return Err(PackError::new(file, join(&ef, "cost.amount"), "must be greater than 0"));
            }
            bounded(file, join(&ef, "cost.amount"), amount)?;
            let zi = zone_ref(file, join(&ef, "cost.rest"), &names, z)?;
            if !rs.zones[zi].restable {
                return Err(PackError::new(file, join(&ef, "cost.rest"), format!("zone `{z}` is not restable (paying tires its cards)")));
            }
            parts.push(Cost::Rest { zone: zi, amount });
        }
    }
    if let Some(d) = &c.discard {
        if d.count == 0 || d.count > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.discard.count"), "must be between 1 and 1000"));
        }
        let mut flt = compile_filter(file, &join(&ef, "cost.discard.filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.hand, d.filter.as_ref(), Side::SelfSide)?;
        if d.filter.as_ref().is_some_and(|f| f.zone.is_some() || !f.zones.is_empty() || f.side.is_some()) {
            return Err(PackError::new(file, join(&ef, "cost.discard.filter"), "a discard cost takes cards from your hand: leave out `side`, `zone` and `zones`"));
        }
        no_source_filter(file, &join(&ef, "cost.discard.filter"), &flt)?;
        flt.zone = rs.roles.hand;
        parts.push(Cost::Discard { filter: flt, count: d.count });
    }
    if c.tire_self {
        parts.push(Cost::RestSelf);
    }
    if let Some(n) = c.return_attached {
        if n <= 0 || n > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.return_attached"), "must be between 1 and 1000"));
        }
        if rs.roles.resource_deck.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.return_attached"), "needs `roles.resource_deck` (the resource deck the cards return to)"));
        }
        parts.push(Cost::ReturnAttached { amount: n });
    }
    if let Some(n) = c.return_resources {
        if n <= 0 || n > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.return_resources"), "must be between 1 and 1000"));
        }
        if rs.roles.resource_deck.is_none() || rs.attach.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.return_resources"), "needs `roles.resource_deck` (the resource deck) and an attach action (its pool)"));
        }
        parts.push(Cost::ReturnResources { amount: n });
    }
    if let Some(m) = &c.move_self {
        let to = zone_ref(file, join(&ef, "cost.move_self.to"), &names, &m.to)?;
        if to == rs.roles.board || Some(to) == rs.roles.primary_unit || Some(to) == rs.roles.support_zone {
            return Err(PackError::new(file, join(&ef, "cost.move_self.to"), "the card leaves the field: name a zone that is not a unit zone"));
        }
        let test = match &m.test {
            None => None,
            Some(t) => {
                if t.zone.is_some() || !t.zones.is_empty() || t.side.is_some() {
                    return Err(PackError::new(file, join(&ef, "cost.move_self.test"), "the test is about this card: leave out `side`, `zone` and `zones`"));
                }
                let f = compile_filter(file, &join(&ef, "cost.move_self.test"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(t), Side::SelfSide)?;
                no_source_filter(file, &join(&ef, "cost.move_self.test"), &f)?;
                Some(f)
            }
        };
        parts.push(Cost::MoveSelf { to, top: m.top, test });
    }
    if let Some(n) = c.mill {
        if n == 0 || n > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.mill"), "must be between 1 and 1000"));
        }
        parts.push(Cost::Mill { count: n });
    }
    if let Some(n) = c.return_active_resources {
        if n <= 0 || n > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.return_active_resources"), "must be between 1 and 1000"));
        }
        if rs.roles.resource_deck.is_none() || rs.attach.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.return_active_resources"), "needs `roles.resource_deck` (the resource deck) and an attach action (its pool)"));
        }
        parts.push(Cost::ReturnActiveResources { amount: n });
    }
    if let Some(r) = &c.return_chosen {
        if r.count == 0 || r.count > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.return_chosen.count"), "must be between 1 and 1000"));
        }
        if rs.roles.resource_deck.is_none() || rs.attach.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.return_chosen"), "needs `roles.resource_deck` (the resource deck) and an attach action (its pool)"));
        }
        if c.return_resources.is_some() {
            return Err(PackError::new(file, join(&ef, "cost.return_chosen"), "use `return_chosen` or `return_resources`, not both"));
        }
        // asked first of the parts that ask (it is written first, rule 8-3-1-1)
        parts.insert(0, Cost::ReturnChosen { count: r.count, or_more: r.or_more });
    }
    if let Some(n) = c.detach_chosen {
        if n == 0 || n > 1000 {
            return Err(PackError::new(file, join(&ef, "cost.detach_chosen"), "must be between 1 and 1000"));
        }
        if rs.attach.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.detach_chosen"), "needs an attach action (its pool)"));
        }
        parts.push(Cost::DetachChosen { count: n });
    }
    if let Some(t) = &c.turn_buffer {
        if rs.damage_zone.is_none() {
            return Err(PackError::new(file, join(&ef, "cost.turn_buffer"), "needs a damage zone in the ruleset"));
        }
        let from = match t.from.as_deref() {
            None | Some("top") => BufferEnd::Top,
            Some("bottom") => BufferEnd::Bottom,
            Some("top-or-bottom") => BufferEnd::Either,
            Some(o) => return Err(PackError::new(file, join(&ef, "cost.turn_buffer.from"), format!("unknown end `{o}` (expected top, bottom or top-or-bottom)"))),
        };
        if t.count == 0 || t.count > 1000 || (from == BufferEnd::Either && t.count != 1) {
            return Err(PackError::new(file, join(&ef, "cost.turn_buffer.count"), "must be between 1 and 1000 (exactly 1 with `top-or-bottom`)"));
        }
        parts.push(Cost::TurnBuffer { count: t.count, up: t.face_up, from });
    }
    for (k, raw) in c.choose.iter().enumerate() {
        let cf = format!("{ef}.cost.choose[{k}]");
        let mut m = raw.as_object().cloned().ok_or_else(|| PackError::new(file, &cf, "a choose part must be an object"))?;
        let count = match m.remove("count").map(|v| v.as_u64()) {
            Some(Some(n)) if (1..=20).contains(&n) => n as u32,
            _ => return Err(PackError::new(file, join(&cf, "count"), "needs a `count` between 1 and 20")),
        };
        // a `give-resource` part names the cards given to each chosen unit `each` (its `count` is the number of units)
        if m.get("block").and_then(|b| b.as_str()) == Some("give-resource") {
            match m.remove("each") {
                Some(e) => {
                    m.insert("count".into(), e);
                }
                None => return Err(PackError::new(file, join(&cf, "each"), "a `give-resource` part needs `each` (cards given to each unit)")),
            }
        }
        let order = match m.remove("order") {
            None => false,
            Some(Value::Bool(b)) => b,
            Some(_) => return Err(PackError::new(file, join(&cf, "order"), "must be true or false")),
        };
        if !matches!(m.get("block").and_then(|b| b.as_str()), Some("remove" | "move" | "rest" | "reveal" | "bonus" | "turn-face" | "give-resource")) {
            return Err(PackError::new(file, join(&cf, "block"), "a cost part is `remove`, `move`, `rest`, `reveal`, `bonus`, `turn-face` or `give-resource`"));
        }
        for key in ["chooser", "pick", "target"] {
            if m.contains_key(key) {
                return Err(PackError::new(file, join(&cf, key), "a cost part is chosen by its own player, exactly `count` cards: leave this out"));
            }
        }
        m.insert("chooser".into(), Value::String("self".into()));
        m.insert("pick".into(), serde_json::json!({"min": count, "max": count}));
        if m.get("block").and_then(|b| b.as_str()) == Some("bonus") {
            m.insert("target".into(), Value::String("chosen".into()));
        }
        let block = match parse_block(file, &cf, rs, &Value::Object(m))? {
            Ok(b) => b,
            Err(n) => return Err(PackError::new(file, join(&cf, "block"), format!("`{n}` cannot be a cost part"))),
        };
        let ok = matches!(block, Block::Remove { .. } | Block::Move { .. } | Block::SetRest { rested: true, .. } | Block::Reveal { .. } | Block::Bonus { .. } | Block::TurnFace { .. })
            // giving pool cards as a cost: exactly the named number, so only active ones and one card per unit
            || matches!(block, Block::Give { count: 1..=10, active_only: true, up_to: false, .. } | Block::Give { count: 1, rested_only: true, up_to: false, .. });
        if !ok {
            return Err(PackError::new(file, join(&cf, "block"), "a cost part is `remove`, `move`, `rest`, `reveal`, `bonus`, `turn-face` or `give-resource` (with `active_only` and `each` 1 to 10)"));
        }
        let sel = block.selector().expect("these blocks select");
        // A cost names your cards ("1 of your Characters") or, written without "your", any player's card ("place 1
        // Character ... at the bottom of the owner's deck"); only a `move` may take another player's card.
        if sel.filter.side != Side::SelfSide && !matches!(block, Block::Move { .. }) && !(matches!(block, Block::SetRest { rested: true, .. } | Block::Give { count: 1, rested_only: true, .. }) && sel.filter.side == Side::Opponent) {
            return Err(PackError::new(file, join(&cf, "filter.side"), "a cost is paid with your own cards (side `self`), except a `move` of any card and a `rest` of the opponent's cards"));
        }
        if !sel.filter.stat_vs.is_empty() {
            return Err(PackError::new(file, join(&cf, "filter.stats"), "a cost part compares stats with numbers only"));
        }
        if order && !matches!(block, Block::Move { to, top: false, .. } if to == rs.roles.library) {
            return Err(PackError::new(file, join(&cf, "order"), "`order` goes with a `move` to the library; only a private batch can order at the top"));
        }
        if order && count > 15 {
            return Err(PackError::new(file, join(&cf, "order"), "at most 15 cards can be ordered together"));
        }
        // one card needs no order, unless the effect's own card goes to the end of the library with it ("place this Character and 1 [X]")
        let with_self = parts.iter().any(|p| p.order_extra(rs.roles.library) > 0);
        if order && count < 2 && !with_self {
            return Err(PackError::new(file, join(&cf, "order"), "one card needs no order (count of 2 or more, or the effect's own card placed with it)"));
        }
        parts.push(Cost::Choose { block: Box::new(block), count, order });
    }
    if let Some(l) = &c.buffer_cards {
        let lf = join(&ef, "cost.buffer_cards");
        let Some(dz) = rs.damage_zone else {
            return Err(PackError::new(file, &lf, "needs a damage zone in the ruleset"));
        };
        let to = zone_ref(file, join(&lf, "to"), &names, &l.to)?;
        if to == dz {
            return Err(PackError::new(file, join(&lf, "to"), "the cards leave the damage zone: name another zone"));
        }
        if l.all {
            if l.from.is_some() || l.count != 1 {
                return Err(PackError::new(file, join(&lf, "all"), "`all` takes every card: leave out `count` and `from`"));
            }
            parts.push(Cost::AllBufferCards { to, nonempty: l.nonempty });
            return Ok(parts);
        }
        if l.nonempty {
            return Err(PackError::new(file, join(&lf, "nonempty"), "`nonempty` requires `all`"));
        }
        let from = match l.from.as_deref() {
            None | Some("top") => BufferEnd::Top,
            Some("bottom") => BufferEnd::Bottom,
            Some("top-or-bottom") => BufferEnd::Either,
            Some(o) => return Err(PackError::new(file, join(&lf, "from"), format!("unknown end `{o}` (expected top, bottom or top-or-bottom)"))),
        };
        if l.count == 0 || l.count > 1000 || (from == BufferEnd::Either && l.count != 1) {
            return Err(PackError::new(file, join(&lf, "count"), "must be between 1 and 1000 (exactly 1 with `top-or-bottom`)"));
        }
        parts.push(Cost::BufferCards { count: l.count, from, to });
    }
    Ok(parts)
}

fn parse_block(file: &str, f: &str, rs: &Ruleset, v: &Value) -> Result<Result<Block, String>, PackError> {
    let Some(map) = v.as_object() else {
        return Err(PackError::new(file, f, "an action must be an object"));
    };
    let Some(name) = map.get("block").and_then(|x| x.as_str()) else {
        return Err(PackError::new(file, join(f, "block"), "missing building block name"));
    };
    let mut rest: Map<String, Value> = map.clone();
    rest.remove("block");
    let rest = Value::Object(rest);
    let names = Names {
        players: rs.players,
        zones: rs.zones.iter().map(|z| z.name.as_str()).collect(),
        counters: rs.counters.iter().map(|z| z.name.as_str()).collect(),
        stats: rs.stats.iter().map(|z| z.as_str()).collect(),
    };
    let positive = |field: &str, n: i64| -> Result<(), PackError> {
        if n <= 0 { Err(PackError::new(file, join(f, field), "must be greater than 0")) } else { Ok(()) }
    };
    Ok(Ok(match name {
        "draw" => {
            let p: PDraw = from_value(file, f, rest)?;
            let amount = count_amount(file, f, rs, p.count, p.amount.as_ref(), p.up_to)?;
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            up_to_who(file, f, p.up_to, who)?;
            Block::Draw { count: p.count, who, up_to: p.up_to, amount }
        }
        "set-number" => {
            let p: PSetNumber = from_value(file, f, rest)?;
            Block::SetNumber { amount: compile_amount(file, &join(f, "amount"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, &p.amount)? }
        }
        "add-resources" => {
            let p: PAddResources = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            match (rs.roles.resource_deck, rs.attach.map(|i| &rs.actions[i])) {
                (Some(_), Some(ActionDef::Attach { pool, .. })) => {
                    if p.rested && !rs.zones[*pool].restable {
                        return Err(PackError::new(file, join(f, "rested"), "the attach pool zone is not restable"));
                    }
                }
                _ => return Err(PackError::new(file, join(f, "block"), "`add-resources` needs `roles.resource_deck` (the resource deck) and an `attach` action (its pool zone)")),
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            up_to_who(file, f, p.up_to, who)?;
            Block::AddResources { count: p.count, rested: p.rested, who, up_to: p.up_to }
        }
        "mill" => {
            let p: PMill = from_value(file, f, rest)?;
            let amount = count_amount(file, f, rs, p.count, p.amount.as_ref(), p.up_to)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            up_to_who(file, f, p.up_to, who)?;
            if p.remember && (p.count != 1 || who != Who::SelfPlayer || p.up_to || amount.is_some()) {
                return Err(PackError::new(file, join(f, "remember"), "`remember` goes with one card of your own deck (count 1, no `up_to` or `amount`)"));
            }
            Block::Mill { count: p.count, who, up_to: p.up_to, amount, remember: p.remember }
        }
        "arrange-buffer" | "arrange-life" => {
            let p: PArrangeBuffer = from_value(file, f, rest)?;
            if rs.damage_zone.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`arrange-buffer` needs a zone declared with `damage_zone`"));
            }
            let theirs = match p.whose.as_deref() {
                None | Some("self") => false,
                Some("opponent") => true,
                Some(o) => return Err(PackError::new(file, join(f, "whose"), format!("`{o}`: use self or opponent"))),
            };
            if p.to_deck > 8 || (theirs && p.to_deck > 0) {
                return Err(PackError::new(file, join(f, "to_deck"), "at most 8, and only from your own buffer"));
            }
            Block::ArrangeBuffer { theirs, to_deck: p.to_deck }
        }
        "look-buffer" | "look-life" => {
            let p: PLookBuffer = from_value(file, f, rest)?;
            if rs.damage_zone.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`look-buffer` needs a zone declared with `damage_zone`"));
            }
            let (mine, theirs) = match p.whose.as_str() {
                "self" => (true, false),
                "opponent" => (false, true),
                "either" => (true, true),
                o => return Err(PackError::new(file, join(f, "whose"), format!("`{o}`: use self, opponent or either"))),
            };
            Block::LookBuffer { mine, theirs }
        }
        "take-buffer" | "take-life" => {
            let p: PTakeBuffer = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            let Some(dz) = rs.damage_zone else {
                return Err(PackError::new(file, join(f, "block"), "`take-buffer` needs a zone declared with `damage_zone`"));
            };
            let to = zone_ref(file, join(f, "to"), &names, &p.to)?;
            if to == dz || to == rs.roles.board || Some(to) == rs.roles.primary_unit || Some(to) == rs.roles.support_zone {
                return Err(PackError::new(file, join(f, "to"), "the cards leave the damage zone for a zone that is not a unit zone"));
            }
            let bottom = match p.from.as_deref() {
                None | Some("top") => false,
                Some("bottom") => true,
                Some(o) => return Err(PackError::new(file, join(f, "from"), format!("unknown end `{o}` (use top or bottom)"))),
            };
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            up_to_who(file, f, p.up_to, who)?;
            if p.keep > 1000 || (p.keep > 0 && p.up_to) {
                return Err(PackError::new(file, join(f, "keep"), "at most 1000, and not with `up_to`"));
            }
            Block::TakeBuffer { count: p.count, bottom, to, who, up_to: p.up_to, keep: p.keep }
        }
        "extra-turn" => {
            if rest.as_object().is_some_and(|m| !m.is_empty()) {
                return Err(PackError::new(file, f, "an `extra-turn` block takes no other fields"));
            }
            Block::ExtraTurn
        }
        "shuffle" => {
            let p: PShuffle = from_value(file, f, rest)?;
            Block::Shuffle { who: p.who.map(Who::from).unwrap_or(Who::SelfPlayer) }
        }
        "discard" => {
            let p: PDiscard = from_value(file, f, rest)?;
            let amount = count_amount(file, f, rs, p.count, p.amount.as_ref(), false)?;
            // a discard asks one card at a time and reads its count at each card: only the effect's number, which stays put
            if amount.as_ref().is_some_and(|a| !matches!(a, Amount::Number)) {
                return Err(PackError::new(file, join(f, "amount"), "a discard's amount can only be the effect's `number`"));
            }
            if amount.is_some() && matches!(p.mode, Some(RawMode::Random)) {
                return Err(PackError::new(file, join(f, "amount"), "not with `mode: random`"));
            }
            Block::Discard { count: p.count, who: p.who.map(Who::from).unwrap_or(Who::SelfPlayer), random: matches!(p.mode, Some(RawMode::Random)), amount }
        }
        "blind-hand" => {
            let p: PBlindHand = from_value(file, f, rest)?;
            if rs.players != 2 || !(1..=2).contains(&p.count) || (!p.discard && !rs.scoped_reveals) {
                return Err(PackError::new(file, f, "blind-hand needs two players, count 1 or 2, and scoped_reveals if not discarding"));
            }
            Block::BlindHand { count: p.count, opponent_owns: !p.self_owns, discard: p.discard, reorder: p.reorder }
        }
        "discard-to" | "draw-to" => {
            let p: PKeep = from_value(file, f, rest)?;
            if p.keep > 1000 {
                return Err(PackError::new(file, join(f, "keep"), "must be between 0 and 1000"));
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            if name == "discard-to" {
                Block::DiscardTo { keep: p.keep, who }
            } else {
                Block::DrawTo { keep: p.keep, who }
            }
        }
        "damage" => {
            let p: PDamage = from_value(file, f, rest)?;
            positive("amount", p.amount)?;
            bounded(file, join(f, "amount"), p.amount)?;
            let counter = match &p.counter {
                Some(c) => Some(counter_ref(file, join(f, "counter"), &names, c)?),
                None => {
                    if rs.damage_zone.is_none() {
                        return Err(PackError::new(file, join(f, "counter"), "a `damage` block without a counter needs a zone declared with `damage_zone`"));
                    }
                    None
                }
            };
            Block::Damage { counter, amount: p.amount, who: p.who.map(Who::from).unwrap_or(Who::Opponent) }
        }
        "remove" => {
            let p: PRemove = from_value(file, f, rest)?;
            match p.target.as_deref() {
                None => {}
                Some("that-card") if p.filter.is_none() && p.chooser.is_none() && p.pick.is_none() => {
                    return Ok(Ok(Block::RemoveThat { require_success: p.require_success }));
                }
                Some("that-card") => return Err(PackError::new(file, join(f, "target"), "a `that-card` target takes no filter, chooser or pick")),
                Some(t) => return Err(PackError::new(file, join(f, "target"), format!("unknown target `{t}` (use `that-card` or a filter)"))),
            }
            if p.require_success {
                return Err(PackError::new(file, join(f, "require_success"), "requires a `that-card` target"));
            }
            let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::Opponent)?;
            if sel.filter.zones().any(|z| z != rs.roles.board && Some(z) != rs.roles.support_zone) {
                return Err(PackError::new(file, join(f, "filter.zone"), "`remove` destroys board cards: the filter zones must be the board or the stage"));
            }
            Block::Remove { sel }
        }
        "move" => {
            let p: PMove = from_value(file, f, rest)?;
            let to = zone_ref(file, join(f, "to"), &names, &p.to)?;
            if (p.private || p.reveal || p.remember_count) && p.target.is_some() {
                return Err(PackError::new(file, f, "`private`, `reveal` and `remember_count` require a move selector"));
            }
            match (p.target.as_deref(), &p.filter) {
                (Some("self"), None) => {
                    if p.chooser.is_some() || p.pick.is_some() {
                        return Err(PackError::new(file, join(f, "target"), "a `self` target takes no chooser or pick"));
                    }
                    let is_unit = |z: usize| z == rs.roles.board || Some(z) == rs.roles.primary_unit || Some(z) == rs.roles.support_zone;
                    if is_unit(to) {
                        return Err(PackError::new(file, join(f, "to"), "the card leaves the field: `to` cannot be a unit zone"));
                    }
                    // `from`: the card itself out of a zone that is not the field ("add this card to your hand" from the trash)
                    let from = match p.from.as_deref() {
                        None => None,
                        Some(z) => {
                            let fz = zone_ref(file, join(f, "from"), &names, z)?;
                            if is_unit(fz) || fz == to {
                                return Err(PackError::new(file, join(f, "from"), "`from` names a zone that is not the field and not `to`"));
                            }
                            Some(fz)
                        }
                    };
                    return Ok(Ok(Block::MoveSelf { to, top: p.top, from }));
                }
                (Some("that-card"), None) => {
                    if p.chooser.is_some() || p.pick.is_some() {
                        return Err(PackError::new(file, join(f, "target"), "a `that-card` target takes no chooser or pick"));
                    }
                    let unit = to == rs.roles.board || Some(to) == rs.roles.primary_unit || Some(to) == rs.roles.support_zone;
                    if unit {
                        return Err(PackError::new(file, join(f, "to"), "`to` cannot be a unit zone (use `play`)"));
                    }
                    let (library_only, from) = match p.from.as_deref() {
                        None => (false, None),
                        Some(z) => {
                            let fz = zone_ref(file, join(f, "from"), &names, z)?;
                            if fz == rs.roles.library {
                                (true, None)
                            } else if fz == to || fz == rs.roles.board || Some(fz) == rs.roles.primary_unit || Some(fz) == rs.roles.support_zone {
                                return Err(PackError::new(file, join(f, "from"), "`from` names the library or a zone that is not a unit zone and not `to`"));
                            } else {
                                (false, Some(fz))
                            }
                        }
                    };
                    if p.face_up && (rs.zones[to].damage.is_none() || from.is_none()) {
                        return Err(PackError::new(file, join(f, "face_up"), "a `that-card` move face up goes from a `from` zone to a damage zone"));
                    }
                    return Ok(Ok(Block::MoveThat { to, top: p.top, library_only, from, face_up: p.face_up }));
                }
                (Some("self"), Some(_)) => return Err(PackError::new(file, join(f, "target"), "a `self` target takes no filter")),
                (Some(t), _) => return Err(PackError::new(file, join(f, "target"), format!("unknown target `{t}` (use `self`, `that-card` or a filter)"))),
                (None, None) => return Err(PackError::new(file, join(f, "filter"), "a move needs a `filter` or `target: \"self\"`")),
                (None, Some(_)) => {}
            }
            if p.from.is_some() {
                return Err(PackError::new(file, join(f, "from"), "`from` goes with `target: \"that-card\"`"));
            }
            let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?;
            if sel.filter.has_zone(to) {
                return Err(PackError::new(file, join(f, "to"), "`to` must differ from the filter zone"));
            }
            check_chooser_sees(file, f, rs, &sel)?;
            if p.face_up && rs.zones[to].damage.is_none() {
                return Err(PackError::new(file, join(f, "face_up"), "only a damage zone holds cards face up: `to` must be the damage zone"));
            }
            if p.remember_count && !p.order {
                return Err(PackError::new(file, join(f, "remember_count"), "`remember_count` requires an ordered move"));
            }
            if p.private && (p.reveal || to != rs.roles.library || sel.filter.zones().any(|z| z != rs.roles.hand)) {
                return Err(PackError::new(file, join(f, "private"), "only a hand-to-library move can keep the moved cards private"));
            }
            if p.reveal && (p.private || p.face_up || p.order || Some(to) != rs.damage_zone || sel.filter.zones().any(|z| z != rs.roles.hand)) {
                return Err(PackError::new(file, join(f, "reveal"), "a reveal on placement is a move from hand to the damage zone face down"));
            }
            let also = match &p.also {
                None => None,
                Some(a) => {
                    if !p.order || p.private {
                        return Err(PackError::new(file, join(f, "also"), "`also` goes with an ordered move of public cards"));
                    }
                    let s2 = compile_selector(file, &join(f, "also"), rs, Some(&a.filter), a.chooser, Some(&a.pick), Side::SelfSide)?;
                    check_chooser_sees(file, &join(f, "also"), rs, &s2)?;
                    if s2.filter.has_zone(to) || s2.filter.zones().any(|z| rs.zones[z].visibility != Visibility::Public) || s2.pick.is_some_and(|k| k.max > 60 || k.count) || sel.pick.is_none() {
                        return Err(PackError::new(file, join(f, "also"), "a second pick moves at most 60 cards of public zones, after a first pick (and counts none)"));
                    }
                    Some(Box::new(s2))
                }
            };
            if p.order {
                if to != rs.roles.library || (p.top && !p.private) || p.face_up {
                    return Err(PackError::new(file, join(f, "order"), "`order` goes with a `move` to the end of the library"));
                }
                // Public moves use the original ordering rule. Private batches keep their faces and order with their owner.
                if !p.private && sel.filter.zones().any(|z| rs.zones[z].visibility != Visibility::Public) {
                    return Err(PackError::new(file, join(f, "order"), "`order` moves cards of public zones or private hand cards"));
                }
                let total = sel.pick.map_or(0, |k| k.max) + also.as_ref().and_then(|a| a.pick).map_or(0, |k| k.max);
                if rs.players != 2 || !(total >= 2 || sel.chooser == Chooser::All) {
                    return Err(PackError::new(file, join(f, "order"), "`order` needs two players and a pick of 2 or more or chooser `all`"));
                }
                // the picks of an ordered move are counted in 6 bits of the task's progress (a pick of the first selector may be counted
                // as the effect's number, "for every 3 cards placed")
                if total > 60 {
                    return Err(PackError::new(file, join(f, "pick"), "an ordered move picks at most 60 cards"));
                }
            }
            Block::Move { sel, to, top: p.top, face_up: p.face_up, order: p.order, private: p.private, reveal: p.reveal, remember_count: p.remember_count, also }
        }
        "rest" | "ready" => {
            let p: PSetRest = from_value(file, f, rest)?;
            if let Some(t) = p.target.as_deref() {
                if t != "self" {
                    return Err(PackError::new(file, join(f, "target"), format!("unknown target `{t}` (use `self` or a filter)")));
                }
                if p.filter.is_some() || p.chooser.is_some() || p.pick.is_some() {
                    return Err(PackError::new(file, join(f, "target"), "a `self` target takes no filter, chooser or pick"));
                }
                return Ok(Ok(Block::SetRestSelf { rested: name == "rest" }));
            }
            let default_side = if name == "rest" { Side::Opponent } else { Side::SelfSide };
            let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), default_side)?;
            for z in sel.filter.zones() {
                if !rs.zones[z].restable {
                    return Err(PackError::new(file, join(f, "filter.zone"), format!("`{name}` changes a card's state: zone `{}` is not restable", rs.zones[z].name)));
                }
            }
            Block::SetRest { sel, rested: name == "rest" }
        }
        "turn-face" => {
            let p: PTurnFace = from_value(file, f, rest)?;
            let sel = compile_selector(file, f, rs, Some(&p.filter), p.chooser, p.pick.as_ref(), Side::SelfSide)?;
            if sel.filter.side != Side::SelfSide || sel.chooser == Chooser::Opponent {
                return Err(PackError::new(file, join(f, "filter.side"), "`turn-face` turns cards of your own: side `self`"));
            }
            for z in sel.filter.zones() {
                if rs.zones[z].damage.is_none() {
                    return Err(PackError::new(file, join(f, "filter.zone"), "`turn-face` turns cards of a damage zone"));
                }
            }
            Block::TurnFace { sel, up: p.face_up }
        }
        "select" => {
            let p: PSelect = from_value(file, f, rest)?;
            let sel = compile_selector(file, f, rs, Some(&p.filter), p.chooser, Some(&p.pick), Side::Opponent)?;
            if sel.pick.is_some_and(|k| k.max != 1) {
                return Err(PackError::new(file, join(f, "pick.max"), "\"the selected card\" is one card: a pick of at most 1"));
            }
            Block::Select { sel, keep: p.keep }
        }
        "reveal" => {
            let p: PReveal = from_value(file, f, rest)?;
            let sel = compile_selector(file, f, rs, Some(&p.filter), p.chooser, p.pick.as_ref(), Side::SelfSide)?;
            // your own cards; the opponent's cards only when nobody chooses them by sight (chooser `random` or `all`: a card of a
            // hand chosen without seeing it, rules 3-4-3, 8-4-4-2)
            let blind = matches!(sel.chooser, Chooser::Random | Chooser::All) && sel.pick.is_none();
            if !(sel.filter.side == Side::SelfSide || (sel.filter.side == Side::Opponent && blind)) || sel.chooser == Chooser::Opponent {
                return Err(PackError::new(file, join(f, "filter.side"), "`reveal` shows cards of your own (side `self`), or the opponent's with chooser `random` or `all`"));
            }
            for z in sel.filter.zones() {
                if rs.zones[z].visibility == Visibility::Public {
                    return Err(PackError::new(file, join(f, "filter.zone"), "`reveal` makes cards of a hidden zone public: the zone is already public"));
                }
                if rs.zones[z].damage.is_some() {
                    return Err(PackError::new(file, join(f, "filter.zone"), "`reveal` cannot reach the damage zone"));
                }
            }
            check_chooser_sees(file, f, rs, &sel)?;
            Block::Reveal { sel }
        }
        "reveal-top" => {
            let p: PRevealTop = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            if p.remember && p.count != 1 {
                return Err(PackError::new(file, join(f, "remember"), "remembering \"that card\" needs `count` 1"));
            }
            let theirs = match p.whose.as_deref() {
                None | Some("self") => false,
                Some("opponent") => true,
                Some(o) => return Err(PackError::new(file, join(f, "whose"), format!("`{o}`: use self or opponent"))),
            };
            let from_buffer = match p.from.as_deref() {
                None | Some("deck") => false,
                Some("damage-buffer" | "life") => {
                    if rs.damage_zone.is_none() || theirs || p.count != 1 || !p.remember {
                        return Err(PackError::new(file, join(f, "from"), "`from: damage-buffer` reveals your own top buffer card (a damage zone), one card, remembered"));
                    }
                    true
                }
                Some(o) => return Err(PackError::new(file, join(f, "from"), format!("`{o}`: use deck or damage-buffer"))),
            };
            Block::RevealTop { count: p.count, remember: p.remember, theirs, from_buffer }
        }
        "peek" => {
            let p: PPeek = from_value(file, f, rest)?;
            if p.count == 0 || p.count > 8 {
                return Err(PackError::new(file, join(f, "count"), "must be between 1 and 8"));
            }
            let theirs = match p.whose.as_deref() {
                None | Some("self") => false,
                Some("opponent") => true,
                Some(o) => return Err(PackError::new(file, join(f, "whose"), format!("`{o}`: use self or opponent"))),
            };
            Block::Peek { count: p.count, theirs }
        }
        "retarget" => {
            let p: PRetarget = from_value(file, f, rest)?;
            if p.target != "that-card" {
                return Err(PackError::new(file, join(f, "target"), "the new target is `that-card` (the card an earlier step selected)"));
            }
            Block::RetargetThat
        }
        "choose-number" => {
            let p: PChooseNumber = from_value(file, f, rest)?;
            bounded(file, join(f, "min"), p.min)?;
            bounded(file, join(f, "max"), p.max)?;
            if p.min < 0 || p.max < p.min || p.max - p.min > 100 {
                return Err(PackError::new(file, join(f, "max"), "needs 0 <= min <= max, at most 101 numbers"));
            }
            Block::ChooseNumber { min: p.min, max: p.max }
        }
        "play" => {
            let p: PPlay = from_value(file, f, rest)?;
            if !rs.actions.iter().any(|a| matches!(a, ActionDef::Play { .. })) {
                return Err(PackError::new(file, join(f, "block"), "`play` needs a play action in the ruleset"));
            }
            let cost = match &p.cost {
                None => PlayCost::Free,
                Some(RawPlayCost { pay: Some(n), free: None }) => {
                    if *n <= 0 {
                        return Err(PackError::new(file, join(f, "cost.pay"), "must be greater than 0"));
                    }
                    bounded(file, join(f, "cost.pay"), *n)?;
                    PlayCost::Pay(*n)
                }
                Some(RawPlayCost { pay: None, free: Some(true) }) => PlayCost::Free,
                Some(_) => return Err(PackError::new(file, join(f, "cost"), "a play cost is `{\"pay\": N}` or `{\"free\": true}`")),
            };
            let src = match p.source.as_deref() {
                Some("self") => {
                    if p.filter.is_some() || p.chooser.is_some() || p.pick.is_some() {
                        return Err(PackError::new(file, join(f, "source"), "a `self` source takes no filter, chooser or pick"));
                    }
                    PlaySource::SelfCard
                }
                Some("that-card") => {
                    if p.filter.is_some() || p.chooser.is_some() || p.pick.is_some() {
                        return Err(PackError::new(file, join(f, "source"), "a `that-card` source takes no filter, chooser or pick"));
                    }
                    PlaySource::ThatCard
                }
                Some("picked") => {
                    if p.filter.is_some() || p.chooser.is_some() || p.pick.is_some() || !matches!(cost, PlayCost::Free) {
                        return Err(PackError::new(file, join(f, "source"), "a `picked` source takes no filter, chooser or pick, and plays for free (`rested` makes the one not chosen enter rested)"));
                    }
                    PlaySource::Picked
                }
                Some(other) => return Err(PackError::new(file, join(f, "source"), format!("unknown source `{other}` (use `self`, `that-card` or a filter)"))),
                None => {
                    if p.filter.is_none() {
                        return Err(PackError::new(file, f, "`play` needs `source: \"self\"` or a `filter`"));
                    }
                    let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?;
                    // your own cards, or (the opponent plays cards of their own, chosen by them, for free) theirs
                    let theirs = sel.filter.side == Side::Opponent && sel.chooser == Chooser::Opponent && matches!(cost, PlayCost::Free);
                    if sel.filter.side != Side::SelfSide && !theirs {
                        return Err(PackError::new(file, join(f, "filter.side"), "you play cards from your own zones: side `self` (or side `opponent` chosen by the opponent, played for free)"));
                    }
                    for z in sel.filter.zones() {
                        if z == rs.roles.board || Some(z) == rs.roles.primary_unit || Some(z) == rs.roles.support_zone {
                            return Err(PackError::new(file, join(f, "filter.zone"), "the card to play must not already be a unit: use the hand, the trash, the library or another zone"));
                        }
                    }
                    check_chooser_sees(file, f, rs, &sel)?;
                    PlaySource::Chosen(sel)
                }
            };
            if p.rested {
                let ok = rs.kinds.iter().any(|k| rs.zones[k.play_to].restable);
                if !ok {
                    return Err(PackError::new(file, join(f, "rested"), "no card kind is played to a restable zone"));
                }
            }
            if p.together && (!matches!(src, PlaySource::Chosen(ref sel) if sel.filter.side == Side::SelfSide
                && sel.pick.is_some_and(|k| k.min == 0 && k.max >= 2 && k.max <= 8 && !k.count))
                || !matches!(cost, PlayCost::Free)) {
                return Err(PackError::new(file, join(f, "together"), "a grouped play picks up to 2 to 8 of your cards for free"));
            }
            if p.group_entries && !matches!(src, PlaySource::Chosen(_)) {
                return Err(PackError::new(file, join(f, "group_entries"), "requires a chosen play"));
            }
            if p.entry_group_start && (!p.group_entries || p.together) {
                return Err(PackError::new(file, join(f, "entry_group_start"), "requires `group_entries` without `together`"));
            }
            Block::Play { src, cost, on_play: p.on_play.unwrap_or(true), rested: p.rested, together: p.together, group_entries: p.group_entries, entry_group_start: p.entry_group_start }
        }
        "invoke" => {
            let p: PInvoke = from_value(file, f, rest)?;
            match (&p.filter, p.taken) {
                (None, true) => Block::Invoke { main: None },
                (Some(filter), false) => {
                    let pk = RawPick { min: 0, max: 1, count: false, total: None, distinct_names: false, distinct_kinds: false };
                    let sel = compile_selector(file, f, rs, Some(filter), Some(RawChooser::SelfPlayer), Some(&pk), Side::SelfSide)?;
                    if sel.filter.side != Side::SelfSide || sel.filter.zones().any(|z| z != rs.roles.hand && z != rs.roles.trash) {
                        return Err(PackError::new(file, join(f, "filter"), "invoke chooses a card from your hand or trash"));
                    }
                    Block::Invoke { main: Some(sel) }
                }
                _ => return Err(PackError::new(file, f, "give a main-effect filter or `taken: true`")),
            }
        }
        "grant-flag" => {
            let p: PGrant = from_value(file, f, rest)?;
            let flag = rs.flags.iter().position(|x| x.name == p.flag).ok_or_else(|| PackError::new(file, join(f, "flag"), format!("unknown flag `{}`", p.flag)))?;
            let mut also = Vec::new();
            for (i, a) in p.also.iter().enumerate() {
                let fi = rs.flags.iter().position(|x| &x.name == a).ok_or_else(|| PackError::new(file, format!("{}[{i}]", join(f, "also")), format!("unknown flag `{a}`")))?;
                if fi != flag && !also.contains(&fi) {
                    also.push(fi);
                }
            }
            let target = match p.target {
                RawBonusTarget::SelfCard => BonusTarget::SelfCard,
                RawBonusTarget::AttackedUnit => BonusTarget::AttackedUnit,
                RawBonusTarget::AttackingUnit => BonusTarget::AttackingUnit,
                RawBonusTarget::ThatCard => BonusTarget::ThatCard,
                RawBonusTarget::ChosenAlly => return Err(PackError::new(file, join(f, "target"), "use target `chosen` with a filter")),
                RawBonusTarget::Chosen => BonusTarget::Chosen(compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?),
            };
            if !matches!(target, BonusTarget::Chosen(_)) && (p.filter.is_some() || p.chooser.is_some() || p.pick.is_some()) {
                return Err(PackError::new(file, join(f, "target"), "only target `chosen` takes a filter, chooser or pick"));
            }
            if let BonusTarget::Chosen(sel) = &target {
                // a status that keeps a card rested through its owner's next refresh may also reach a Stage or a resource card of the
                // attach pool (rule 6-2-4: those cards are set active in the Refresh Phase too)
                let refresh_only = std::iter::once(flag).chain(also.iter().copied()).all(|fi| rs.flags[fi].meaning == FlagMeaning::SkipRefresh);
                let pool = rs.attach.and_then(|i| if let ActionDef::Attach { pool, .. } = &rs.actions[i] { Some(*pool) } else { None });
                for z in sel.filter.zones() {
                    let ok = z == rs.roles.board || Some(z) == rs.roles.primary_unit || (refresh_only && (Some(z) == rs.roles.support_zone || Some(z) == pool));
                    if !ok {
                        return Err(PackError::new(file, join(f, "filter.zone"), "`grant-flag` applies to units: the zones must be the board or the primary unit zone (a skip-refresh status also the support zone and the attach pool)"));
                    }
                }
            }
            let duration = duration_ref(file, f, p.duration.as_deref())?;
            Block::Grant { flag, also, target, duration }
        }
        "return-resources" => {
            let p: PReturnResources = from_value(file, f, rest)?;
            if p.down_to.is_some() {
                if p.count != 0 || p.from != "field" {
                    return Err(PackError::new(file, join(f, "down_to"), "`down_to` goes with `from: field` and no `count`"));
                }
            } else {
                positive("count", p.count as i64)?;
            }
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            if rs.roles.resource_deck.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`return-resources` needs `roles.resource_deck` (the resource deck)"));
            }
            if p.from == "field" {
                if rs.attach.is_none() {
                    return Err(PackError::new(file, join(f, "from"), "`field` needs an attach action (its pool zone)"));
                }
                let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
                if !matches!(who, Who::SelfPlayer | Who::Opponent) {
                    return Err(PackError::new(file, join(f, "who"), "one player returns and chooses the cards: `self` or `opponent`"));
                }
                let down_to = match &p.down_to {
                    Some(v) => Some(compile_amount(file, &join(f, "down_to"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, v)?),
                    None => None,
                };
                if p.active_only && p.down_to.is_some() {
                    return Err(PackError::new(file, join(f, "active_only"), "`active_only` goes with a `count`, not with `down_to`"));
                }
                return Ok(Ok(Block::ReturnChosen { count: p.count, who, down_to, active_only: p.active_only }));
            }
            if p.who.is_some() || p.active_only {
                return Err(PackError::new(file, join(f, "who"), "`who` and `active_only` go with `from: field`"));
            }
            let from = match p.from.as_str() {
                "attached" => ReturnFrom::Attached,
                "pool" => {
                    if rs.attach.is_none() {
                        return Err(PackError::new(file, join(f, "from"), "`pool` needs an attach action (its pool zone)"));
                    }
                    ReturnFrom::Pool
                }
                other => return Err(PackError::new(file, join(f, "from"), format!("unknown source `{other}` (use `attached`, `pool` or `field`)"))),
            };
            Block::ReturnResources { count: p.count, from }
        }
        "bonus" => {
            let p: PBonus = from_value(file, f, rest)?;
            bounded(file, join(f, "amount"), p.amount)?;
            // several picked cards one by one: the engine remembers the picks so no unit is picked twice (`State::picked`)
            let target = match p.target {
                RawBonusTarget::SelfCard => BonusTarget::SelfCard,
                RawBonusTarget::AttackedUnit => BonusTarget::AttackedUnit,
                RawBonusTarget::AttackingUnit => BonusTarget::AttackingUnit,
                RawBonusTarget::ThatCard => BonusTarget::ThatCard,
                RawBonusTarget::ChosenAlly => {
                    if p.filter.is_some() || p.chooser.is_some() {
                        return Err(PackError::new(file, join(f, "target"), "`chosen-ally` takes no filter or chooser; use target `chosen`"));
                    }
                    BonusTarget::Chosen(compile_selector(file, f, rs, None, None, None, Side::SelfSide)?)
                }
                RawBonusTarget::Chosen => BonusTarget::Chosen(compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?),
            };
            if let BonusTarget::Chosen(sel) = &target {
                for z in sel.filter.zones() {
                    if z != rs.roles.board && Some(z) != rs.roles.primary_unit {
                        return Err(PackError::new(file, join(f, "filter.zone"), "`bonus` applies to units: the filter zone must be the board or the primary unit zone"));
                    }
                }
            }
            let duration = duration_ref(file, f, p.duration.as_deref())?;
            let scale = match &p.scale {
                None => None,
                Some(sc) => Some(compile_scale(file, &join(f, "scale"), rs, sc)?),
            };
            if p.to_zero && (p.amount != 0 || scale.is_some()) {
                return Err(PackError::new(file, join(f, "to_zero"), "`to_zero` takes `amount` 0 and no scale"));
            }
            if scale.as_ref().is_some_and(|sc| matches!(sc.by, Amount::ThatCard(_))) && !matches!(target, BonusTarget::SelfCard) {
                // a pick makes its card "that card" before the bonus is worked out
                return Err(PackError::new(file, join(f, "scale.by"), "a bonus scaled by \"that card\" goes to the effect's own card (`target: self`)"));
            }
            Block::Bonus { stat: stat_ref(file, join(f, "stat"), &names, &p.stat)?, amount: p.amount, target, duration, scale, to_zero: p.to_zero }
        }
        "set-base" => {
            let p: PSetBase = from_value(file, f, rest)?;
            let copy = match (p.value, p.copy.as_deref()) {
                (Some(v), None) => {
                    bounded(file, join(f, "value"), v)?;
                    None
                }
                (None, Some("opponent-primary-unit" | "opponent-leader")) => Some(CopyFrom::OpponentPrimaryUnit),
                (None, Some("that-card")) => Some(CopyFrom::ThatCard),
                (None, Some("attacking-unit")) => Some(CopyFrom::AttackingUnit),
                (None, Some("each-other")) => Some(CopyFrom::EachOther),
                (None, Some(o)) => return Err(PackError::new(file, join(f, "copy"), format!("`{o}`: use opponent-primary-unit, that-card or attacking-unit"))),
                _ => return Err(PackError::new(file, join(f, "value"), "give exactly one of `value` and `copy`")),
            };
            let target = match p.target {
                RawBonusTarget::SelfCard => BonusTarget::SelfCard,
                RawBonusTarget::ThatCard => BonusTarget::ThatCard,
                RawBonusTarget::Chosen => BonusTarget::Chosen(compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?),
                _ => return Err(PackError::new(file, join(f, "target"), "`set-base` targets `self`, `that-card` or `chosen`")),
            };
            if let BonusTarget::Chosen(sel) = &target {
                for z in sel.filter.zones() {
                    if z != rs.roles.board && Some(z) != rs.roles.primary_unit {
                        return Err(PackError::new(file, join(f, "filter.zone"), "`set-base` applies to units: the filter zone must be the board or the primary unit zone"));
                    }
                }
                if sel.pick.is_some_and(|k| k.max > 8) {
                    return Err(PackError::new(file, join(f, "pick.max"), "at most 8"));
                }
            }
            let duration = duration_ref(file, f, p.duration.as_deref())?;
            if matches!(duration, BonusDuration::OwnerNextRefresh) {
                return Err(PackError::new(file, join(f, "duration"), "a base value is set for the battle, the turn or longer"));
            }
            if copy == Some(CopyFrom::EachOther) {
                let ok = matches!(&target, BonusTarget::Chosen(sel) if sel.pick.is_some_and(|k| k.min == 2 && k.max == 2) && matches!(sel.chooser, Chooser::SelfPlayer));
                if !ok {
                    return Err(PackError::new(file, join(f, "copy"), "`each-other` swaps the values of a pick of exactly two cards (`chosen`, `pick` 2 and 2)"));
                }
            } else if copy.is_some() && !matches!(target, BonusTarget::SelfCard | BonusTarget::ThatCard) {
                return Err(PackError::new(file, join(f, "target"), "a copied base value goes to `self` or `that-card`"));
            }
            if copy.is_some() && matches!(target, BonusTarget::ThatCard) && copy == Some(CopyFrom::ThatCard) {
                return Err(PackError::new(file, join(f, "copy"), "\"that card\" cannot copy itself"));
            }
            Block::SetBase { stat: stat_ref(file, join(f, "stat"), &names, &p.stat)?, value: p.value.unwrap_or(0), target, duration, copy }
        }
        "give-resource" => {
            let p: PGive = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            if rs.attach.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`give-resource` needs an `attach` action in the ruleset (its pool zone and unit rules)"));
            }
            // a pick of several units gives `count` cards to each picked unit (each unit once, rule 8-4-4-1)
            let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::SelfSide)?;
            // each unit is given cards of its owner's pool: your units yours, the opponent's units theirs (side `opponent`)
            if sel.filter.side == Side::Any && (p.count != 1 || sel.pick.is_none_or(|k| k.max != 1) || sel.chooser != Chooser::SelfPlayer) || sel.chooser == Chooser::Opponent {
                return Err(PackError::new(file, join(f, "filter.side"), "the units are your own (side `self`) or the opponent's (side `opponent`), chosen by you"));
            }
            for z in sel.filter.zones() {
                if z != rs.roles.board && Some(z) != rs.roles.primary_unit {
                    return Err(PackError::new(file, join(f, "filter.zone"), "`give-resource` gives to units: the zones must be the board or the primary unit zone"));
                }
            }
            if p.active_only && p.rested_only == Some(true) {
                return Err(PackError::new(file, join(f, "active_only"), "`active_only` and `rested_only` exclude each other"));
            }
            if p.any_state && (p.active_only || p.rested_only.is_some() || sel.pick.is_some_and(|k| k.max != 1) || sel.chooser != Chooser::SelfPlayer) {
                return Err(PackError::new(file, join(f, "any_state"), "`any_state` goes with neither `rested_only` nor `active_only`, one unit chosen by you (`pick` at most 1)"));
            }
            if p.up_to && (sel.pick.is_none() || sel.chooser != Chooser::SelfPlayer || sel.filter.side == Side::Any) {
                return Err(PackError::new(file, join(f, "up_to"), "`up_to` requires a `pick` with units on one side chosen by the effect's controller"));
            }
            let rested_only = p.rested_only.unwrap_or(!p.active_only && !p.any_state);
            if rested_only {
                if let Some(ActionDef::Attach { pool, .. }) = rs.attach.map(|i| &rs.actions[i]) {
                    if !rs.zones[*pool].restable {
                        return Err(PackError::new(file, join(f, "rested_only"), "the attach pool zone is not restable"));
                    }
                }
            }
            Block::Give { sel, count: p.count, rested_only, active_only: p.active_only, any_state: p.any_state, up_to: p.up_to }
        }
        "win" => {
            if rest.as_object().is_some_and(|m| !m.is_empty()) {
                return Err(PackError::new(file, f, "`win` takes no fields"));
            }
            Block::Win
        }
        "remember" | "recall-attached" => {
            if rest.as_object().is_some_and(|m| !m.is_empty()) {
                return Err(PackError::new(file, f, format!("`{name}` takes no fields")));
            }
            if name == "remember" { Block::Remember } else { Block::RecallAttached }
        }
        "move-given" => {
            let p: PMoveGiven = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 60 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 60"));
            }
            if rs.attach.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`move-given` needs an `attach` action in the ruleset"));
            }
            let sel = compile_selector(file, f, rs, Some(&p.filter), None, None, Side::SelfSide)?;
            if sel.filter.side != Side::SelfSide || sel.filter.zones().any(|z| z != rs.roles.board && Some(z) != rs.roles.primary_unit) {
                return Err(PackError::new(file, join(f, "filter"), "`move-given` gives to one of your units: side `self`, the board or the primary unit zone"));
            }
            Block::MoveGiven { sel, count: p.count }
        }
        "ready-resources" | "rest-resources" => {
            let p: PSetResources = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            match rs.attach.map(|i| &rs.actions[i]) {
                Some(ActionDef::Attach { pool, .. }) if rs.zones[*pool].restable => {}
                _ => return Err(PackError::new(file, join(f, "block"), format!("`{name}` needs an `attach` action whose pool zone is restable"))),
            }
            Block::SetResources {
                rested: name == "rest-resources",
                count: p.count,
                who: p.who.map(Who::from).unwrap_or(if name == "rest-resources" { Who::Opponent } else { Who::SelfPlayer }),
                up_to: p.up_to,
            }
        }
        "player-rule" => {
            let p: PPlayerRule = from_value(file, f, rest)?;
            if p.snapshot && p.rule != "replace" {
                return Err(PackError::new(file, join(f, "snapshot"), "`snapshot` belongs to a `replace` rule"));
            }
            let duration = duration_ref(file, f, p.duration.as_deref())?;
            if duration == BonusDuration::OwnerNextRefresh || (duration == BonusDuration::EndOfBattle && p.rule != "no-block") {
                return Err(PackError::new(file, join(f, "duration"), "a player rule lasts for the turn or longer (a `no-block` rule also for the battle)"));
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            if matches!(who, Who::EachPlayer) {
                return Err(PackError::new(file, join(f, "who"), "a player rule binds one player (`self` or `opponent`)"));
            }
            if !p.from.is_empty() && p.rule != "no-play" {
                return Err(PackError::new(file, join(f, "from"), "`from` belongs to a `no-play` rule"));
            }
            if p.allow_free_effects && p.rule != "no-play" {
                return Err(PackError::new(file, join(f, "allow_free_effects"), "belongs to a `no-play` rule"));
            }
            if p.by_kind.is_some() && p.rule != "no-ready-resources" {
                return Err(PackError::new(file, join(f, "by_kind"), "`by_kind` belongs to a `no-ready-resources` rule"));
            }
            let rule = match (p.rule.as_str(), &p.filter) {
                ("no-buffer-to-hand" | "no-life-to-hand", None) if p.instead_of.is_none() && p.discard.is_none() => {
                    if rs.damage_zone.is_none() {
                        return Err(PackError::new(file, join(f, "rule"), "`no-buffer-to-hand` needs a zone declared with `damage_zone`"));
                    }
                    PlayerRule::NoBufferToHand
                }
                ("no-draw", None) if p.instead_of.is_none() && p.discard.is_none() => PlayerRule::NoDraw,
                ("negate-triggers", None) if p.instead_of.is_none() && p.discard.is_none() && !p.triggers.is_empty() => {
                    let mut v = Vec::new();
                    for (k, name) in p.triggers.iter().enumerate() {
                        let t = trigger_by_name(name).ok_or_else(|| PackError::new(file, join(f, &format!("triggers[{k}]")), format!("unknown trigger `{name}`")))?;
                        if matches!(t, Trigger::Activate | Trigger::OnResponse) {
                            return Err(PackError::new(file, join(f, &format!("triggers[{k}]")), "only triggered effects can be negated this way (not `activate` or `on-response`)"));
                        }
                        v.push(t);
                    }
                    PlayerRule::NegateTriggers(v)
                }
                ("next-play-cost", Some(raw)) if p.instead_of.is_none() && p.discard.is_none() => {
                    let amount = p.amount.unwrap_or(0);
                    if !(1..=1000).contains(&amount) {
                        return Err(PackError::new(file, join(f, "amount"), "a `next-play-cost` rule lowers the cost by 1 to 1000"));
                    }
                    let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.hand, Some(raw), Side::SelfSide)?;
                    no_source_filter(file, &join(f, "filter"), &flt)?;
                    if flt.side != Side::SelfSide || flt.zones().any(|z| z != rs.roles.hand) || !flt.stat_vs.is_empty() || flt.rested.is_some() || flt.attached.is_some() || flt.face_up.is_some() {
                        return Err(PackError::new(file, join(f, "filter"), "a `next-play-cost` rule is about your own cards played from your hand (printed data, kinds, words and stats)"));
                    }
                    if duration != BonusDuration::EndOfTurn {
                        return Err(PackError::new(file, join(f, "duration"), "a `next-play-cost` rule lasts for this turn"));
                    }
                    PlayerRule::NextPlayCost { filter: flt, amount }
                }
                ("no-ready-resources", None) if p.instead_of.is_none() && p.discard.is_none() => {
                    if !matches!(rs.attach.map(|i| &rs.actions[i]), Some(ActionDef::Attach { .. })) {
                        return Err(PackError::new(file, join(f, "rule"), "`no-ready-resources` needs an attach action (its pool zone)"));
                    }
                    let by_kind = match &p.by_kind {
                        None => None,
                        Some(k) => Some(rs.kinds.iter().position(|x| &x.name == k).ok_or_else(|| PackError::new(file, join(f, "by_kind"), format!("unknown kind `{k}`")))?),
                    };
                    PlayerRule::NoReadyResources { by_kind }
                }
                ("no-play", flt) => {
                    let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.hand, flt.as_ref(), Side::Any)?;
                    no_source_filter(file, &join(f, "filter"), &flt)?;
                    if !flt.stat_vs.is_empty() || flt.rested.is_some() || flt.attached.is_some() || flt.face_up.is_some() {
                        return Err(PackError::new(file, join(f, "filter"), "a no-play filter tests the card itself: printed data, kinds, words and stats only"));
                    }
                    let mut from = Vec::new();
                    for (k, z) in p.from.iter().enumerate() {
                        from.push(zone_ref(file, format!("{}[{k}]", join(f, "from")), &names, z)?);
                    }
                    PlayerRule::NoPlay { filter: flt, from, allow_free_effects: p.allow_free_effects }
                }
                ("no-attack", Some(raw)) if p.instead_of.is_none() && p.discard.is_none() => {
                    let attacker = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(raw), Side::SelfSide)?;
                    no_source_filter(file, &join(f, "filter"), &attacker)?;
                    let Some(traw) = &p.target else { return Err(PackError::new(file, join(f, "target"), "a `no-attack` rule names the cards that may not be attacked")) };
                    let target = compile_filter(file, &join(f, "target"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(traw), Side::Opponent)?;
                    no_source_filter(file, &join(f, "target"), &target)?;
                    if attacker.side != Side::SelfSide || !attacker.stat_vs.is_empty() || !target.stat_vs.is_empty() || target.that_card.is_some() || attacker.that_card.is_some() {
                        return Err(PackError::new(file, join(f, "filter"), "a `no-attack` rule names your own attackers and tests cards without amounts"));
                    }
                    PlayerRule::NoAttack { attacker, target }
                }
                ("no-block", flt) if p.instead_of.is_none() && p.discard.is_none() => match flt {
                    None => PlayerRule::NoBlock(None),
                    // "cannot activate a [Blocker] Character that has 4000 power or less": the unit's values when it would block
                    Some(raw) => {
                        let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(raw), Side::Any)?;
                        no_source_filter(file, &join(f, "filter"), &flt)?;
                        if !flt.stat_vs.is_empty() || flt.face_up.is_some() {
                            return Err(PackError::new(file, join(f, "filter"), "a no-block filter tests the unit: stats with numbers, state, printed data"));
                        }
                        PlayerRule::NoBlock(Some(flt))
                    }
                },
                ("replace", flt) => {
                    let instead_of = p.instead_of.as_deref().and_then(trigger_by_name).filter(|t| t.is_leaving_replacement());
                    let Some(instead_of) = instead_of else {
                        return Err(PackError::new(file, join(f, "instead_of"), "`replace` needs `instead_of`: instead-of-destroy, instead-of-destroy-in-battle or instead-of-leave"));
                    };
                    if p.discard != Some(1) {
                        return Err(PackError::new(file, join(f, "discard"), "`replace` trashes exactly 1 hand card instead (`discard: 1`)"));
                    }
                    let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, flt.as_ref(), Side::Any)?;
                    no_source_filter(file, &join(f, "filter"), &flt)?;
                    if !flt.stat_vs.is_empty() || flt.face_up.is_some() {
                        return Err(PackError::new(file, join(f, "filter"), "a replacement filter tests the card itself"));
                    }
                    PlayerRule::Replace { instead_of, filter: flt, discard: 1, snapshot: p.snapshot }
                }
                (_, _) if p.instead_of.is_some() || p.discard.is_some() => {
                    return Err(PackError::new(file, join(f, "instead_of"), "`instead_of` and `discard` belong to a `replace` rule"));
                }
                ("no-buffer-to-hand" | "no-life-to-hand" | "no-ready-resources" | "no-draw", Some(_)) => return Err(PackError::new(file, join(f, "filter"), format!("`{}` takes no filter", p.rule))),
                (o, _) => return Err(PackError::new(file, join(f, "rule"), format!("unknown player rule `{o}` (use no-play, no-block, replace, no-buffer-to-hand, no-draw or no-ready-resources)"))),
            };
            Block::PlayerRule { rule, who, duration }
        }
        "cancel-action" => {
            let _p: PCancel = from_value(file, f, rest)?;
            Block::CancelAction
        }
        "check" => {
            let p: PCheck = from_value(file, f, rest)?;
            if p.conditions.is_empty() {
                return Err(PackError::new(file, join(f, "conditions"), "a check needs at least one condition"));
            }
            let mut conditions = Vec::new();
            for (j, c) in p.conditions.iter().enumerate() {
                match parse_condition(file, &format!("{}[{j}]", join(f, "conditions")), rs, c)? {
                    Ok(c) => conditions.push(c),
                    Err(n) => return Ok(Err(n)),
                }
            }
            Block::Check { conditions }
        }
        "look-top" => {
            let p: PLookTop = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            let lib = rs.roles.library;
            let filter = match &p.filter {
                None => None,
                Some(_) => {
                    let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), lib, p.filter.as_ref(), Side::SelfSide)?;
                    no_source_filter(file, &join(f, "filter"), &flt)?;
                    if flt.zone != lib || !flt.extra_zones.is_empty() || flt.side != Side::SelfSide || flt.rested.is_some() || flt.attached.is_some() {
                        return Err(PackError::new(file, join(f, "filter"), "a look-top filter looks at your own library: leave out `zone`, `rested` and `attached`, and use side `self`"));
                    }
                    Some(flt)
                }
            };
            let to = match &p.to {
                None => rs.roles.hand,
                Some(z) => zone_ref(file, join(f, "to"), &names, z)?,
            };
            if to == lib {
                return Err(PackError::new(file, join(f, "to"), "the taken card cannot go back to the library"));
            }
            let take = p.take.unwrap_or(1);
            if take > MAX_TAKE {
                return Err(PackError::new(file, join(f, "take"), format!("must be at most {MAX_TAKE}")));
            }
            let rest = match p.rest.as_deref() {
                None | Some("bottom") => LookRest::Bottom,
                Some("top") => LookRest::Top,
                Some("top-or-bottom") => LookRest::TopOrBottom,
                Some("trash") => LookRest::Trash,
                Some(o) => return Err(PackError::new(file, join(f, "rest"), format!("unknown place `{o}` (use bottom, top, top-or-bottom or trash)"))),
            };
            if p.order_rest && rest != LookRest::Bottom {
                return Err(PackError::new(file, join(f, "order_rest"), "`order_rest` is for the bottom; the top is always ordered and the trash never"));
            }
            if p.play {
                if p.to.is_some() || take > MAX_PLAY_TAKE || (take > 1 && (p.count_up_to || !matches!(rest, LookRest::Bottom | LookRest::Trash))) {
                    return Err(PackError::new(file, join(f, "play"), format!("a played card is a card taken: no `to`, and at most {MAX_PLAY_TAKE} (more than 1 only with the rest at the bottom or in the trash, and a fixed `count`)")));
                }
                if !rs.actions.iter().any(|a| matches!(a, ActionDef::Play { .. })) {
                    return Err(PackError::new(file, join(f, "play"), "`play` needs a play action in the ruleset"));
                }
            } else if p.rested {
                return Err(PackError::new(file, join(f, "rested"), "`rested` goes with `play`"));
            }
            if p.face_up && (rs.zones[to].damage.is_none() || p.play) {
                return Err(PackError::new(file, join(f, "face_up"), "`face_up` puts the taken card face up on top of a damage zone (`to`)"));
            }
            if p.top && (rs.zones[to].damage.is_none() || p.play || take > 1) {
                return Err(PackError::new(file, join(f, "top"), "`top` takes at most one card to the top of a damage zone"));
            }
            if p.reveal_taken && (!p.top || p.face_up) {
                return Err(PackError::new(file, join(f, "reveal_taken"), "the taken card goes face down to the top of the damage zone"));
            }
            if p.private_take && (p.play || p.face_up || p.reveal || p.reveal_taken || rs.zones[to].visibility == Visibility::Public) {
                return Err(PackError::new(file, join(f, "private_take"), "requires taking an unrevealed card into a non-public zone"));
            }
            Block::LookTop { count: p.count, filter, to, order_rest: p.order_rest, take, optional: p.take.is_some(), rest, play: p.play, rested: p.rested, reveal: p.reveal, face_up: p.face_up, top: p.top, reveal_taken: p.reveal_taken, private_take: p.private_take, count_up_to: p.count_up_to }
        }
        "find" => {
            let p: PSearch = from_value(file, f, rest)?;
            let flt = compile_filter(file, &join(f, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.library, Some(&p.filter), Side::SelfSide)?;
            no_source_filter(file, &join(f, "filter"), &flt)?;
            if flt.side != Side::SelfSide || !flt.extra_zones.is_empty() || flt.rested.is_some() || flt.attached.is_some() {
                return Err(PackError::new(file, join(f, "filter"), "a search looks at a zone of your own: use side `self`, and leave out `rested` and `attached`"));
            }
            // The searched zone defaults to the library (compile_filter's default zone is the one passed as `board`).
            let to = zone_ref(file, join(f, "to"), &names, &p.to)?;
            if to == flt.zone {
                return Err(PackError::new(file, join(f, "to"), "`to` must differ from the searched zone"));
            }
            if rs.zones[flt.zone].visibility == Visibility::Public && flt.zone != rs.roles.library {
                // allowed: searching a public zone is just choosing; nothing hidden is shown
            }
            Block::Search { filter: flt, to, shuffle: p.shuffle }
        }
        "detach" => {
            let p: PDetach = from_value(file, f, rest)?;
            positive("count", p.count as i64)?;
            if p.count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be at most 1000"));
            }
            if rs.attach.is_none() {
                return Err(PackError::new(file, join(f, "block"), "`detach` needs an `attach` action in the ruleset"));
            }
            let target = match p.target {
                None | Some(RawDetachTarget::SelfCard) => {
                    if p.filter.is_some() || p.chooser.is_some() {
                        return Err(PackError::new(file, join(f, "target"), "a `self` target takes no filter or chooser (use target `chosen`)"));
                    }
                    DetachTarget::SelfCard
                }
                Some(RawDetachTarget::Chosen) => {
                    if p.pick.as_ref().is_some_and(|k| k.max > 1) {
                        return Err(PackError::new(file, join(f, "pick.max"), "a detach cannot be done to several picked cards one by one; use a pick of at most 1"));
                    }
                    let sel = compile_selector(file, f, rs, p.filter.as_ref(), p.chooser, p.pick.as_ref(), Side::Opponent)?;
                    for z in sel.filter.zones() {
                        if z != rs.roles.board && Some(z) != rs.roles.primary_unit {
                            return Err(PackError::new(file, join(f, "filter.zone"), "`detach` works on units: the zone must be the board or the primary unit zone"));
                        }
                    }
                    DetachTarget::Chosen(sel)
                }
            };
            Block::Detach { count: p.count, target }
        }
        "add-to-damage" => {
            let p: PAddToDamage = from_value(file, f, rest)?;
            let Some(dz) = rs.damage_zone else {
                return Err(PackError::new(file, join(f, "block"), "`add-to-damage` needs a zone declared with `damage_zone`"));
            };
            let from = zone_ref(file, join(f, "from"), &names, &p.from)?;
            if from == dz || !rs.zones[from].ordered {
                return Err(PackError::new(file, join(f, "from"), "the source must be an ordered zone other than the damage zone (its top card moves)"));
            }
            let count = p.count.unwrap_or(1);
            if count == 0 || count > 1000 {
                return Err(PackError::new(file, join(f, "count"), "must be between 1 and 1000"));
            }
            let who = p.who.map(Who::from).unwrap_or(Who::SelfPlayer);
            up_to_who(file, f, p.up_to, who)?;
            Block::AddToDamage { from, count, face_up: p.face_up, who, up_to: p.up_to }
        }
        other => return Ok(Err(other.to_string())),
    }))
}

fn compile_card(file: &str, raw: RawCard, rs: &Ruleset) -> Result<CardDef, PackError> {
    if raw.id.is_empty() {
        return Err(PackError::new(file, "id", "id must not be empty"));
    }
    let stem = file.rsplit('/').next().unwrap_or(file).trim_end_matches(".json");
    if stem != raw.id {
        return Err(PackError::new(file, "id", format!("file name must match the card id (`{}`)", raw.id)));
    }
    let Some(kind) = rs.kinds.iter().position(|k| k.name == raw.kind) else {
        return Err(PackError::new(file, "kind", format!("unknown card kind `{}`", raw.kind)));
    };
    let mut stats = vec![0i64; rs.stats.len()];
    for (k, v) in &raw.stats {
        let Some(i) = rs.stats.iter().position(|s| s == k) else {
            return Err(PackError::new(file, format!("stats.{k}"), "stat is not declared in the ruleset"));
        };
        bounded(file, format!("stats.{k}"), *v)?;
        stats[i] = *v;
    }
    for (i, v) in stats.iter().enumerate() {
        if *v < rs.stat_mins[i] {
            return Err(PackError::new(
                file,
                format!("stats.{}", rs.stats[i]),
                format!("value {v} is below this stat's minimum {} (a missing stat counts as 0)", rs.stat_mins[i]),
            ));
        }
    }
    let names = Names {
        players: rs.players,
        zones: rs.zones.iter().map(|z| z.name.as_str()).collect(),
        counters: rs.counters.iter().map(|z| z.name.as_str()).collect(),
        stats: rs.stats.iter().map(|z| z.as_str()).collect(),
    };
    let mut attrs: Vec<String> = Vec::new();
    for a in raw.attribute.iter().chain(raw.attributes.iter()) {
        if !attrs.contains(a) {
            attrs.push(a.clone());
        }
    }
    let mut needs: Vec<String> = Vec::new();
    let mut effects: Vec<Effect> = Vec::new();
    for (i, e) in raw.effects.iter().enumerate() {
        let ef = format!("effects[{i}]");
        let trigger = match trigger_by_name(e.trigger.as_str()) {
            Some(t) => t,
            None => {
                let other = e.trigger.as_str();
                return Err(PackError::new(
                    file,
                    join(&ef, "trigger"),
                    format!("unknown trigger `{other}` (expected one of {})", TRIGGER_NAMES.join(", ")),
                ));
            }
        };
        let when = match &e.when {
            None => None,
            // Rule 8-1-3-4: a replacement effect that watches other cards ("if your {X} type Character would be K.O.'d"): the card that
            // would leave, as it is on the field now (state included: "your rested Character"), always a card of the effect's owner
            Some(w) if trigger.is_replacement() => {
                if w.zone.is_some() || !w.zones.is_empty() || w.attached.is_some() || w.face_up.is_some() || w.only_source || matches!(w.side, Some(RawSide::Opponent | RawSide::Any)) {
                    return Err(PackError::new(file, join(&ef, "when"), "a replacement effect's `when` names a card of its owner on the field: side `self`, no `zone`, `zones`, `attached`, `face_up` or `only_source`"));
                }
                let wf = compile_filter(file, &join(&ef, "when"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(w), Side::SelfSide)?;
                if !wf.stat_vs.is_empty() {
                    return Err(PackError::new(file, join(&ef, "when.stats"), "a replacement effect's `when` compares stats with numbers only"));
                }
                Some(wf)
            }
            Some(w) => {
                if trigger == Trigger::OnBufferLeft {
                    let wf = compile_filter(file, &join(&ef, "when"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(w), Side::SelfSide)?;
                    // the card may be face down: only whose damage zone it left is tested
                    if !wf.tests_no_card() || w.zone.is_some() || !w.zones.is_empty() {
                        return Err(PackError::new(file, join(&ef, "when"), "an `on-buffer-left` filter names only the `side` (whose damage zone)"));
                    }
                    Some(wf)
                } else {
                if !matches!(trigger, Trigger::OnBlock | Trigger::OnAttacked | Trigger::OnLeave | Trigger::OnCardPlayed | Trigger::OnOpponentAttack | Trigger::OnBattleEnd | Trigger::OnCardDestroyed | Trigger::OnCardActivated | Trigger::OnRested | Trigger::OnTriggerActivated | Trigger::OnOwnAttack | Trigger::OnGiven | Trigger::OnResourcesReturned) {
                    return Err(PackError::new(file, join(&ef, "when"), "only `on-block`, `on-attacked`, `on-leave`, `on-card-played`, `on-opponent-attack`, `on-battle-end`, `on-ko`, `on-card-activated`, `on-rested`, `on-trigger-activated`, `on-own-attack`, `on-given` and `on-resources-returned` effects have a `when` filter"));
                }
                if w.zone.is_some() || !w.zones.is_empty() || w.rested.is_some() || w.attached.is_some() || w.face_up.is_some() {
                    return Err(PackError::new(file, join(&ef, "when"), "a `when` filter looks at the printed card (side, kind, words, flags, base stats): leave out `zone`, `zones`, `rested` and `attached`"));
                }
                let wf = compile_filter(file, &join(&ef, "when"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(w), Side::SelfSide)?;
                no_source_filter(file, &join(&ef, "when"), &wf)?;
                Some(wf)
                }
            }
        };
        let window = match (trigger, &e.window) {
            (Trigger::OnResponse, Some(name)) => Some(
                rs.windows
                    .iter()
                    .position(|w| &w.name == name)
                    .ok_or_else(|| PackError::new(file, join(&ef, "window"), format!("unknown response window `{name}`")))?,
            ),
            (Trigger::OnResponse, None) => {
                return Err(PackError::new(file, join(&ef, "window"), "an on-response effect must name its response window"));
            }
            (_, Some(_)) => {
                return Err(PackError::new(file, join(&ef, "window"), "only on-response effects have a window"));
            }
            (_, None) => None,
        };
        // a replacement effect whose replacing action is all cost ("you may rest 1 of your cards instead") has no action
        if e.actions.is_empty() && !(trigger.is_replacement() && (e.cost.is_some() || e.required)) {
            return Err(PackError::new(file, join(&ef, "actions"), "an effect needs at least one action"));
        }
        let mut conditions = Vec::new();
        for (j, c) in e.conditions.iter().enumerate() {
            match parse_condition(file, &format!("{ef}.conditions[{j}]"), rs, c)? {
                Ok(condition) if condition.uses_chosen_card() => return Err(PackError::new(file, format!("{ef}.conditions[{j}]"), "`that-card` is only allowed in a `check` block")),
                Ok(c) => conditions.push(c),
                Err(n) => {
                    if !needs.contains(&n) {
                        needs.push(n)
                    }
                }
            }
        }
        if trigger == Trigger::Activate && !rs.actions.iter().any(|a| matches!(a, ActionDef::Activate { .. })) {
            return Err(PackError::new(file, join(&ef, "trigger"), "an `activate` effect needs an action of kind `activate` in the ruleset"));
        }
        let cost = e.cost.as_ref().map(|cost| compile_cost(file, &ef, rs, &names, cost)).transpose()?;
        let once = match e.once_per_turn {
            None => None,
            Some(o) => {
                if trigger == Trigger::OnResponse || trigger == Trigger::OnTaken {
                    return Err(PackError::new(file, join(&ef, "once_per_turn"), "`on-response` and `on-taken` effects have no once-per-turn limit (a response is played from a hand, a taken card is used once)"));
                }
                Some(match o {
                    RawOnce::Card => OnceScope::Card,
                    RawOnce::Name => OnceScope::Name,
                })
            }
        };
        if trigger == Trigger::Activate && e.optional {
            return Err(PackError::new(file, join(&ef, "optional"), "an `activate` effect is chosen by starting it; it is never `optional`"));
        }
        if trigger == Trigger::OnTaken && cost.is_some() {
            // Using a taken card's effect must reveal it (so a question about paying shows nothing new), and its cost is paid as
            // part of saying yes to the one question every taken card gets.
            let reveals = rs.damage_zone.and_then(|z| rs.zones[z].damage).is_some_and(|d| d.reveal_to.is_some());
            if !reveals {
                return Err(PackError::new(
                    file,
                    join(&ef, "cost"),
                    "an `on-taken` effect can have a cost only when using it reveals the card (`damage_zone.reveal_to`): otherwise a question about paying would show that the card has an effect",
                ));
            }
            if raw.effects.iter().filter(|x| x.trigger == "on-taken").count() > 1 {
                return Err(PackError::new(file, join(&ef, "cost"), "an `on-taken` effect with a cost must be the card's only `on-taken` effect"));
            }
            if e.optional {
                return Err(PackError::new(file, join(&ef, "optional"), "an `on-taken` effect with a cost is chosen by the taken-card question (paying is part of the yes)"));
            }
        }
        let by = match e.by.as_deref() {
            None => None,
            Some(b) => {
                if !matches!(trigger, Trigger::OnDestroyed | Trigger::OnLeave | Trigger::OnCardDestroyed | Trigger::OnResourcesReturned | Trigger::OnDiscarded | Trigger::OnRested) && !trigger.is_replacement() {
                    return Err(PackError::new(file, join(&ef, "by"), "only `on-destroyed`, `on-leave`, `on-ko`, `on-resources-returned`, `on-discarded`, `on-rested` and replacement effects have `by`"));
                }
                Some(match b {
                    "self" => ByWho::SelfPlayer,
                    "opponent" => ByWho::Opponent,
                    "effect" => ByWho::AnyEffect,
                    o => return Err(PackError::new(file, join(&ef, "by"), format!("unknown `by` `{o}` (use self, opponent or effect)"))),
                })
            }
        };
        let by_card = match &e.by_card {
            None => None,
            Some(w) => {
                if !matches!(trigger, Trigger::OnDestroyed | Trigger::OnLeave | Trigger::OnCardDestroyed | Trigger::OnResourcesReturned | Trigger::OnDiscarded | Trigger::OnRested | Trigger::OnCardPlayed) && !trigger.is_replacement() {
                    return Err(PackError::new(file, join(&ef, "by_card"), "only `on-destroyed`, `on-leave`, `on-ko`, `on-resources-returned`, `on-discarded`, `on-rested`, `on-card-played` and replacement effects have `by_card`"));
                }
                if w.zone.is_some() || !w.zones.is_empty() || w.rested.is_some() || w.attached.is_some() || w.face_up.is_some() {
                    return Err(PackError::new(file, join(&ef, "by_card"), "`by_card` looks at the printed card (side, kind, words, flags, base stats): leave out `zone`, `zones`, `rested`, `attached` and `face_up`"));
                }
                let wf = compile_filter(file, &join(&ef, "by_card"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(w), Side::SelfSide)?;
                no_source_filter(file, &join(&ef, "by_card"), &wf)?;
                Some(wf)
            }
        };
        let min_count = match e.min_count {
            None => 1,
            Some(n) if trigger == Trigger::OnResourcesReturned && (1..=1000).contains(&n) => n,
            Some(_) => return Err(PackError::new(file, join(&ef, "min_count"), "`min_count` (1 to 1000) belongs to an `on-resources-returned` effect")),
        };
        if trigger == Trigger::OnResourcesReturned && rs.roles.resource_deck.is_none() {
            return Err(PackError::new(file, join(&ef, "trigger"), "`on-resources-returned` needs `roles.resource_deck`"));
        }
        let from = match &e.from {
            None => None,
            Some(z) if trigger == Trigger::OnCardPlayed => {
                let names = Names { players: rs.players, zones: rs.zones.iter().map(|z| z.name.as_str()).collect(), counters: vec![], stats: vec![] };
                Some(zone_ref(file, join(&ef, "from"), &names, z)?)
            }
            Some(_) => return Err(PackError::new(file, join(&ef, "from"), "`from` belongs to an `on-card-played` effect")),
        };
        // `on-life-left`: the zone the card went to (kept in `from`, the zone of the event)
        let from = match &e.to {
            None => from,
            Some(z) if trigger == Trigger::OnBufferLeft => {
                if rs.damage_zone.is_none() {
                    return Err(PackError::new(file, join(&ef, "trigger"), "`on-buffer-left` needs a zone declared with `damage_zone`"));
                }
                let names = Names { players: rs.players, zones: rs.zones.iter().map(|z| z.name.as_str()).collect(), counters: vec![], stats: vec![] };
                Some(zone_ref(file, join(&ef, "to"), &names, z)?)
            }
            // `on-leave`: only a card that went to this zone ("returned to the owner's hand"), a zone that is not a unit zone
            Some(z) if trigger == Trigger::OnLeave && e.from.is_none() => {
                let names = Names { players: rs.players, zones: rs.zones.iter().map(|z| z.name.as_str()).collect(), counters: vec![], stats: vec![] };
                let zi = zone_ref(file, join(&ef, "to"), &names, z)?;
                if zi == rs.roles.board || Some(zi) == rs.roles.primary_unit || Some(zi) == rs.roles.support_zone {
                    return Err(PackError::new(file, join(&ef, "to"), "a card leaves the field for a zone that is not a unit zone"));
                }
                Some(zi)
            }
            Some(_) => return Err(PackError::new(file, join(&ef, "to"), "`to` belongs to an `on-buffer-left` or `on-leave` effect")),
        };
        let mut actions = Vec::new();
        push_actions(file, &ef, rs, trigger, &e.actions, &mut actions, &mut needs, false)?;
        if trigger.is_replacement() {
            // Rule 8-1-3-4. The short form "you may trash 1 card from your hand instead" (no cost, `when` or `by`, one `discard` of 1
            // card) offers the hand cards (or no). Any other form is asked yes or no: its `cost` is the replacing action that must be
            // possible in full (8-1-3-4-5), its actions follow it ("that card" is the card that stays).
            if e.optional || window.is_some() {
                return Err(PackError::new(file, join(&ef, "trigger"), "a replacement effect takes no `optional` or window (it is always asked)"));
            }
            if e.required && (e.optional || trigger == Trigger::OnResponse) {
                return Err(PackError::new(file, join(&ef, "required"), "a `required` replacement is never asked, so it is not `optional`"));
            }
            if trigger == Trigger::InsteadOfDamage && e.when.is_some() {
                return Err(PackError::new(file, join(&ef, "when"), "an `instead-of-damage` effect replaces damage to its controller: it has no `when`"));
            }
            let public_rest = matches!(actions.as_slice(), [Block::SetRest { sel, rested: true }]
                if sel.pick.is_some_and(|pick| pick.min > 0) && sel.filter.zones().all(|zone| rs.zones[zone].visibility == Visibility::Public));
            if needs.is_empty() && cost.is_none() && e.when.is_none() && e.by.is_none() && !e.required && e.or.is_none() && !public_rest && !matches!(actions.as_slice(), [Block::Discard { count: 1, who: Who::SelfPlayer, random: false, amount: None }]) {
                return Err(PackError::new(file, join(&ef, "actions"), "a replacement without a `cost`, `when` or `by` takes one own-card `discard` or a required public `rest` selection"));
            }
        }
        // `once_group`: the first effect of the card in the same group keeps the shared limit (all of them once per turn, one scope)
        let once_slot = match &e.once_group {
            None => effects.len(),
            Some(gname) => {
                if once.is_none() || gname.is_empty() {
                    return Err(PackError::new(file, join(&ef, "once_group"), "`once_group` goes with `once_per_turn` and names a group"));
                }
                let first = raw.effects.iter().position(|x| x.once_group.as_deref() == Some(gname.as_str())).unwrap_or(effects.len());
                if first < effects.len() && effects[first].once != once {
                    return Err(PackError::new(file, join(&ef, "once_group"), "the effects of a group share one once-per-turn scope"));
                }
                first
            }
        };
        if e.once_group.is_some() && raw.effects.iter().filter(|x| x.once_group == e.once_group).count() < 2 {
            return Err(PackError::new(file, join(&ef, "once_group"), "a `once_group` is shared by two or more effects of the card"));
        }
        if e.remember_cost && !cost.as_ref().is_some_and(|c| c.question_parts().iter().any(|p| matches!(p, Cost::Discard { .. } | Cost::Choose { .. }))) {
            return Err(PackError::new(file, join(&ef, "remember_cost"), "`remember_cost` needs a cost that picks or trashes a card (a `discard` or `choose` part)"));
        }
        if (e.required || e.or.is_some()) && !trigger.is_replacement() {
            return Err(PackError::new(file, join(&ef, "required"), "`required` and `or` belong to a replacement effect (`instead-of-...`)"));
        }
        let or_event = match &e.or {
            None => None,
            Some(o) => {
                let t = trigger_by_name(&o.trigger).filter(|t| t.is_replacement()).ok_or_else(|| PackError::new(file, join(&join(&ef, "or"), "trigger"), "the second event is a replacement trigger (`instead-of-...`)"))?;
                let b = match o.by.as_deref() {
                    None => None,
                    Some("self") => Some(ByWho::SelfPlayer),
                    Some("opponent") => Some(ByWho::Opponent),
                    Some("effect") => Some(ByWho::AnyEffect),
                    Some(x) => return Err(PackError::new(file, join(&join(&ef, "or"), "by"), format!("unknown `by` `{x}` (use self, opponent or effect)"))),
                };
                if (t == Trigger::InsteadOfDamage) != (trigger == Trigger::InsteadOfDamage) {
                    return Err(PackError::new(file, join(&join(&ef, "or"), "trigger"), "damage is replaced by its own effect: both events are about cards leaving the field"));
                }
                Some((t, b))
            }
        };
        let invoked_timing = match e.invoked_timing.as_deref() {
            None => None,
            Some(name) => {
                let timing = trigger_by_name(name).filter(|timing| matches!(timing, Trigger::OnPlay | Trigger::OnAttack | Trigger::OnDestroyed));
                if trigger != Trigger::OnTaken || timing.is_none() {
                    return Err(PackError::new(file, join(&ef, "invoked_timing"), "a taken-card effect may invoke on-play, on-attack or on-destroyed"));
                }
                timing
            }
        };
        if e.exclude_taken_cause && by_card.is_none() {
            return Err(PackError::new(file, join(&ef, "exclude_taken_cause"), "excluding a cause timing requires `by_card`"));
        }
        effects.push(Effect { trigger, invoked_timing, window, conditions, cost, optional: e.optional, once, once_slot, when, by, by_card, exclude_taken_cause: e.exclude_taken_cause, required: e.required, or_event, min_count, from, actions, remember_cost: e.remember_cost });
    }
    let mut flags: Vec<usize> = Vec::new();
    for (i, fl) in raw.flags.iter().enumerate() {
        let Some(fi) = rs.flags.iter().position(|x| &x.name == fl) else {
            return Err(PackError::new(file, format!("flags[{i}]"), format!("unknown flag `{fl}` (not declared in the ruleset `flags`)")));
        };
        if rs.flags[fi].meaning == FlagMeaning::EffectsNegated {
            return Err(PackError::new(file, format!("flags[{i}]"), "a card cannot print `effects-negated`: it is a status given for a while"));
        }
        if rs.flags[fi].meaning == FlagMeaning::AttackCost && rs.flags[fi].amount.is_some() {
            return Err(PackError::new(file, format!("flags[{i}]"), "a card cannot print `attack-cost-discard`: it is a status given for a while"));
        }
        if !flags.contains(&fi) {
            flags.push(fi);
        }
    }
    let mut continuous = Vec::new();
    for (i, c) in raw.continuous.iter().enumerate() {
        let cf = format!("continuous[{i}]");
        let mut conditions = Vec::new();
        for (j, cd) in c.conditions.iter().enumerate() {
            match parse_condition(file, &format!("{cf}.conditions[{j}]"), rs, cd)? {
                Ok(condition) if condition.uses_chosen_card() => return Err(PackError::new(file, format!("{cf}.conditions[{j}]"), "`that-card` is only allowed in a `check` block")),
                Ok(Cond::AttackTarget(_)) => return Err(PackError::new(file, format!("{cf}.conditions[{j}]"), "`attack-target` is not a condition of a continuous effect")),
                Ok(cd) => conditions.push(cd),
                Err(n) => {
                    if !needs.contains(&n) {
                        needs.push(n)
                    }
                }
            }
        }
        let stat = match (&c.stat, c.amount, c.cost) {
            (None, None, None) => None,
            (Some(sn), Some(a), None) => {
                bounded(file, join(&cf, "amount"), a)?;
                Some((stat_ref(file, join(&cf, "stat"), &names, sn)?, a))
            }
            (None, None, Some(a)) if c.in_hand => {
                bounded(file, join(&cf, "cost"), a)?;
                if c.filter.is_some() || c.flag.is_some() {
                    return Err(PackError::new(file, join(&cf, "in_hand"), "a cost change from the hand changes this card only: leave out `filter` and `flag`"));
                }
                let Some(cs) = rs.actions.iter().find_map(|x| if let ActionDef::Play { cost_stat, .. } = x { Some(*cost_stat) } else { None }) else {
                    return Err(PackError::new(file, join(&cf, "cost"), "a cost change needs a play action in the ruleset"));
                };
                Some((cs, a))
            }
            (None, None, Some(a)) => {
                bounded(file, join(&cf, "cost"), a)?;
                if c.filter.is_none() || c.flag.is_some() {
                    return Err(PackError::new(file, join(&cf, "cost"), "a cost change needs a `filter` (which cards it applies to) and no `flag`"));
                }
                let Some(cs) = rs.actions.iter().find_map(|x| if let ActionDef::Play { cost_stat, .. } = x { Some(*cost_stat) } else { None }) else {
                    return Err(PackError::new(file, join(&cf, "cost"), "a cost change needs a play action in the ruleset"));
                };
                Some((cs, a))
            }
            _ => return Err(PackError::new(file, &cf, "`stat` and `amount` go together (a cost change uses `cost` alone)")),
        };
        let flag = match &c.flag {
            None => None,
            Some(fl) => Some(
                rs.flags.iter().position(|x| &x.name == fl).ok_or_else(|| PackError::new(file, join(&cf, "flag"), format!("unknown flag `{fl}`")))?,
            ),
        };
        let set_base = match &c.set_base {
            None => None,
            Some(sb) => {
                let si = stat_ref(file, join(&join(&cf, "set_base"), "stat"), &names, &sb.stat)?;
                let v = match (sb.value, sb.copy.as_deref()) {
                    (Some(v), None) => {
                        bounded(file, join(&join(&cf, "set_base"), "value"), v)?;
                        BaseValue::Value(v)
                    }
                    (None, Some("own-primary-unit" | "own-leader")) if rs.roles.primary_unit.is_some() => BaseValue::OwnPrimaryUnit,
                    _ => return Err(PackError::new(file, join(&cf, "set_base"), "give `value` (a number) or `copy: \"own-primary-unit\"` (a ruleset with a primary unit zone)")),
                };
                if stat.is_some() || flag.is_some() || c.in_hand || c.scale.is_some() {
                    return Err(PackError::new(file, join(&cf, "set_base"), "a base value set goes alone (no `stat`, `flag`, `cost`, `scale` or `in_hand`)"));
                }
                Some((si, v))
            }
        };
        let attack = match (&c.attack_only, &c.attack_not) {
            (None, None) => None,
            (Some(_), Some(_)) => return Err(PackError::new(file, join(&cf, "attack_only"), "use `attack_only` or `attack_not`, not both")),
            (a, b) => {
                let (only, raw_f) = match (a, b) {
                    (Some(f), _) => (true, f),
                    (_, Some(f)) => (false, f),
                    _ => unreachable!(),
                };
                let key = if only { "attack_only" } else { "attack_not" };
                if stat.is_some() || flag.is_some() || set_base.is_some() || c.in_hand || c.scale.is_some() || c.vs.is_some() {
                    return Err(PackError::new(file, join(&cf, key), "an attack limit goes alone (no `stat`, `flag`, `cost`, `set_base`, `scale`, `vs` or `in_hand`)"));
                }
                let flt = compile_filter(file, &join(&cf, key), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(raw_f), Side::Opponent)?;
                no_source_filter(file, &join(&cf, key), &flt)?;
                if !flt.stat_vs.is_empty() || flt.face_up.is_some() {
                    return Err(PackError::new(file, join(&cf, key), "an attack limit tests the card attacked"));
                }
                Some((only, flt))
            }
        };
        if c.attack_alternative.as_ref().is_some_and(|(group, member)| {
            !attack.as_ref().is_some_and(|(only, _)| *only) || group.is_empty() || !matches!(member, 1 | 2)
        }) {
            return Err(PackError::new(file, join(&cf, "attack_alternative"), "requires `attack_only` and a [group, member] pair with member 1 or 2"));
        }
        let play_rested = match &c.play_rested {
            None => None,
            Some(raw_f) => {
                if stat.is_some() || flag.is_some() || set_base.is_some() || attack.is_some() || c.in_hand || c.scale.is_some() || c.vs.is_some() || c.cost.is_some() || c.filter.is_some() {
                    return Err(PackError::new(file, join(&cf, "play_rested"), "a rested-play rule goes alone (no `stat`, `flag`, `cost`, `set_base`, `scale`, `vs`, `filter` or `in_hand`)"));
                }
                if raw_f.zone.is_some() || !raw_f.zones.is_empty() || raw_f.rested.is_some() || raw_f.attached.is_some() || raw_f.face_up.is_some() {
                    return Err(PackError::new(file, join(&cf, "play_rested"), "this filter tests the printed data of the card played: leave out `zone`, `zones`, `rested`, `attached` and `face_up`"));
                }
                let flt = compile_filter(file, &join(&cf, "play_rested"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(raw_f), Side::SelfSide)?;
                no_source_filter(file, &join(&cf, "play_rested"), &flt)?;
                if !flt.stat_vs.is_empty() || flt.that_card.is_some() || !flt.attached_vs.is_empty() || !flt.stats.is_empty() {
                    return Err(PackError::new(file, join(&cf, "play_rested"), "this filter tests printed data only (`base_stats`, kinds, words)"));
                }
                Some(flt)
            }
        };
        let negate = match &c.negate {
            None => None,
            Some(n) => {
                // read while the others are worked out, so it stands alone: no condition, no other change
                if !conditions.is_empty() || stat.is_some() || flag.is_some() || set_base.is_some() || attack.is_some() || play_rested.is_some() || c.cost.is_some() || c.in_hand {
                    return Err(PackError::new(file, join(&cf, "negate"), "a negation stands alone: no conditions, `stat`, `flag`, `cost`, `set_base`, attack limit or `play_rested`"));
                }
                Some(match n {
                    RawNegate::All => {
                        let ok = c.filter.as_ref().is_some_and(|f| f.stats.is_empty() && f.base_stats.is_empty() && f.rested.is_none() && f.attached.is_none() && f.attached_count.is_none());
                        if !ok {
                            return Err(PackError::new(file, join(&cf, "negate"), "`all` negates the units its `filter` reaches (printed data: kinds, words, colours, names; no stats, `rested` or `attached`)"));
                        }
                        Negate::All
                    }
                    RawNegate::Triggers(names) => {
                        if c.filter.is_some() || names.is_empty() {
                            return Err(PackError::new(file, join(&cf, "negate"), "`triggers` negates the controller's effects with those triggers: name at least one and leave out `filter`"));
                        }
                        let mut v = Vec::new();
                        for (k, name) in names.iter().enumerate() {
                            let t = trigger_by_name(name).ok_or_else(|| PackError::new(file, join(&join(&cf, "negate"), &format!("triggers[{k}]")), format!("unknown trigger `{name}`")))?;
                            if matches!(t, Trigger::Activate | Trigger::OnResponse) {
                                return Err(PackError::new(file, join(&join(&cf, "negate"), &format!("triggers[{k}]")), "only triggered effects can be negated this way (not `activate` or `on-response`)"));
                            }
                            v.push(t);
                        }
                        Negate::Triggers(v)
                    }
                })
            }
        };
        if c.place_given && (stat.is_some() || flag.is_some() || set_base.is_some() || attack.is_some() || play_rested.is_some() || negate.is_some() || c.cost.is_some() || c.in_hand || c.filter.is_some() || rs.attach.is_none()) {
            return Err(PackError::new(file, join(&cf, "place_given"), "`place_given` stands alone (conditions allowed, no filter) and needs an `attach` action in the ruleset"));
        }
        if stat.is_none() && flag.is_none() && set_base.is_none() && attack.is_none() && play_rested.is_none() && negate.is_none() && !c.place_given {
            return Err(PackError::new(file, &cf, "a continuous effect needs a `stat` bonus, a `flag`, a `set_base`, an attack limit, a `play_rested` rule, a `negate` or `place_given`"));
        }
        if flag.is_some_and(|f| rs.flags[f].meaning == FlagMeaning::EffectsNegated) {
            // negation is read while continuous effects are worked out, so it cannot itself be one (no cycle)
            return Err(PackError::new(file, join(&cf, "flag"), "`effects-negated` is given only as a status for a while"));
        }
        if flag.is_some_and(|f| rs.flags[f].meaning == FlagMeaning::AttackCost) {
            return Err(PackError::new(file, join(&cf, "flag"), "an `attack-cost` flag cannot be granted by a continuous effect"));
        }
        let hand_counter = stat.is_some_and(|(stat, _)| rs.windows.iter().filter_map(|w| w.counter.as_ref())
            .any(|dc| dc.from == rs.roles.hand && (dc.stat == stat || dc.second_stat == Some(stat))));
        if c.in_hand && ((c.cost.is_none() && !hand_counter) || c.filter.is_some() || flag.is_some()) {
            return Err(PackError::new(file, join(&cf, "in_hand"), "an effect in the hand changes only its own stat (no filter or flag)"));
        }
        let to = match &c.filter {
            None => ContTarget::SelfCard,
            Some(_) => {
                let flt = compile_filter(file, &join(&cf, "filter"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, c.filter.as_ref(), Side::SelfSide)?;
                if flt.only_source || !flt.stat_vs.is_empty() {
                    return Err(PackError::new(file, join(&cf, "filter"), "a continuous effect's filter cannot use `only_source` (leave out the filter for the card itself) or compare a stat with an `amount`"));
                }
                // A continuous effect reaches units (board, leader); a `cost` change also reaches cards in other
                // zones such as the hand, and a stat change or a base value set may reach the hand of its controller ("all Stage
                // cards in your hand have a +3000 Counter", rule 2-8-2: the text says where it works).
                for z in flt.zones() {
                    let unit = z == rs.roles.board || Some(z) == rs.roles.primary_unit;
                    let own_hand = z == rs.roles.hand && flt.side == Side::SelfSide && flag.is_none();
                    if !unit && c.cost.is_none() && !own_hand {
                        return Err(PackError::new(file, join(&join(&cf, "filter"), "zone"), "a continuous effect applies to units: the zone must be the board or the primary unit zone (only a `cost` change may reach other zones, and a stat change or base value your own hand)"));
                    }
                    if !unit && rs.zones[z].damage.is_some() {
                        return Err(PackError::new(file, join(&join(&cf, "filter"), "zone"), "a cost change cannot reach the damage zone"));
                    }
                }
                ContTarget::Others(flt)
            }
        };
        let scale = match &c.scale {
            None => None,
            Some(sc) => {
                if c.stat.is_none() {
                    return Err(PackError::new(file, join(&cf, "scale"), "a scale multiplies a `stat` amount"));
                }
                Some(compile_scale(file, &join(&cf, "scale"), rs, sc)?)
            }
        };
        let vs = match &c.vs {
            None => None,
            Some(_) => {
                let ok = flag.is_some_and(|f| matches!(rs.flags[f].meaning, FlagMeaning::CannotBeDestroyedInBattle | FlagMeaning::CannotBeDestroyedByEffects | FlagMeaning::CannotBeRestedByOpponentEffects));
                if !ok || stat.is_some() {
                    return Err(PackError::new(file, join(&cf, "vs"), "`vs` belongs to a protection flag (meaning `cannot-be-destroyed-in-battle`, `cannot-be-destroyed-by-effects` or `cannot-be-rested-by-opponent-effects`) with no stat"));
                }
                let flt = compile_filter(file, &join(&cf, "vs"), &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, c.vs.as_ref(), Side::Any)?;
                no_source_filter(file, &join(&cf, "vs"), &flt)?;
                if flt.face_up.is_some() {
                    return Err(PackError::new(file, join(&cf, "vs"), "a `vs` filter tests the other card itself"));
                }
                Some(flt)
            }
        };
        continuous.push(Continuous { conditions, after_continuous: c.after_continuous, to, stat, flag, in_hand: c.in_hand, scale, vs, set_base, attack, attack_alternative: c.attack_alternative.clone(), play_rested, negate, place_given: c.place_given });
    }
    let rules = match &raw.rules {
        None => CardRules::default(),
        Some(r) => {
            if Some(kind) != rs.kinds.iter().position(|k| k.start_zone.is_some() && k.start_zone == rs.roles.primary_unit) {
                return Err(PackError::new(file, "rules", "only a primary unit card changes the rules of the game"));
            }
            let printed = |f: &str, raw: &RawFilter| -> Result<Filter, PackError> {
                if raw.zone.is_some() || !raw.zones.is_empty() || raw.side.is_some() || raw.rested.is_some() || raw.attached.is_some() || raw.face_up.is_some() {
                    return Err(PackError::new(file, f, "a deck rule tests printed data: leave out `side`, `zone`, `zones`, `rested`, `attached` and `face_up`"));
                }
                let flt = compile_filter(file, f, &rs.zones, &rs.kinds, &rs.stats, &flag_names(rs), rs.roles.board, Some(raw), Side::SelfSide)?;
                no_source_filter(file, f, &flt)?;
                Ok(flt)
            };
            let deck_only = match &r.deck_only {
                None => None,
                Some(f) => Some(printed("rules.deck_only", f)?),
            };
            let mut deck_not = Vec::new();
            for (k, f) in r.deck_not.iter().enumerate() {
                deck_not.push(printed(&format!("rules.deck_not[{k}]"), f)?);
            }
            let mut kind_counts = Vec::new();
            for (kn, n) in &r.kind_counts {
                let ki = rs.kinds.iter().position(|k| &k.name == kn).ok_or_else(|| PackError::new(file, format!("rules.kind_counts.{kn}"), format!("unknown kind `{kn}`")))?;
                if *n > 1000 {
                    return Err(PackError::new(file, format!("rules.kind_counts.{kn}"), "at most 1000"));
                }
                kind_counts.push((ki, *n));
            }
            let face_up_buffer = match r.face_up_buffer.as_deref() {
                None => FaceUpBufferRule::Default,
                Some("deck-bottom") => FaceUpBufferRule::DamageToLibrary,
                Some("deck-bottom-on-hand-move") => FaceUpBufferRule::ReplaceHandWithLibrary,
                Some(o) => return Err(PackError::new(file, "rules.face_up_buffer", format!("unknown `{o}` (use deck-bottom or deck-bottom-on-hand-move)"))),
            };
            if face_up_buffer != FaceUpBufferRule::Default && rs.damage_zone.is_none() {
                return Err(PackError::new(file, "rules.face_up_buffer", "needs a zone declared with `damage_zone`"));
            }
            let deck_out = match r.deck_out.as_deref() {
                None => DeckOutChange::Lose,
                Some("win") => DeckOutChange::Win,
                Some("end-of-turn") => DeckOutChange::EndOfTurn,
                Some(o) => return Err(PackError::new(file, "rules.deck_out", format!("unknown `{o}` (use win or end-of-turn)"))),
            };
            CardRules { deck_only, deck_not, kind_counts, face_up_buffer, mirror_uses_turn_order: r.mirror_uses_turn_order, deck_out }
        }
    };
    if raw.block.as_ref().is_some_and(|b| b.trim().is_empty() || b.trim() != b) {
        return Err(PackError::new(file, "block", "expected a nonempty block ID"));
    }
    let preview = match raw.status.as_deref() {
        None => false,
        Some("preview") => true,
        Some(o) => return Err(PackError::new(file, "status", format!("unknown status `{o}` (use preview, or leave it out for a released card)"))),
    };
    Ok(CardDef {
        preview,
        block: raw.block,
        id: raw.id,
        name: raw.name,
        kind,
        stats,
        colors: raw.colors,
        traits: raw.traits,
        rarity: raw.rarity,
        attribute: attrs.first().cloned(),
        attributes: attrs,
        effects,
        continuous,
        flags,
        alt_names: raw.also_names,
        any_copies: raw.any_copies,
        rules,
        text: raw.text,
        verified: raw.verified.map(|v| Verified { ruleset_version: v.ruleset_version, date: v.date, tests: v.tests }),
        needs,
        attach_bonus: None,
        resource_first: false,
        supplied_by: None,
    })
}

// ---------------------------------------------------------------- whole pack

impl Game {
    /// Load a pack from in-memory files: `(path, contents)` with `/` separators, relative
    /// to the pack root. The core does no file access; the caller reads the files.
    pub fn load(files: &[(String, String)]) -> Result<Game, PackError> {
        Game::load_shared(files, None)
    }

    fn load_shared(files: &[(String, String)], mut shared: Option<&mut Loader>) -> Result<Game, PackError> {
        let mut sorted: Vec<&(String, String)> = files
            .iter()
            .filter(|(p, _)| {
                p == MANIFEST_FILE
                    || p == RULESET_FILE
                    || (p.starts_with("cards/") && p.ends_with(".json"))
                    || (p.starts_with("decks/") && p.ends_with(".json"))
                    || (p.starts_with("formats/") && p.ends_with(".json"))
            })
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        // `cards/` sorts first, so the hash of the cards alone is a prefix of the pack hash.
        let after_cards = sorted.partition_point(|(p, _)| p.starts_with("cards/"));
        let mut cards_hash: u64 = 0xcbf2_9ce4_8422_2325;
        for (p, c) in &sorted[..after_cards] {
            hash_file(&mut cards_hash, p, c);
        }
        let mut hash = cards_hash;
        for (p, c) in &sorted[after_cards..] {
            hash_file(&mut hash, p, c);
        }
        let get = |path: &str| sorted.iter().find(|(p, _)| p == path).map(|(_, c)| c.as_str());
        let manifest_text = get(MANIFEST_FILE).ok_or_else(|| PackError::new(MANIFEST_FILE, "", "file is missing"))?;
        let ruleset_text = get(RULESET_FILE).ok_or_else(|| PackError::new(RULESET_FILE, "", "file is missing"))?;
        let rm: RawManifest = parse_file(MANIFEST_FILE, manifest_text)?;
        if let Some(required) = &rm.min_engine {
            let minimum = semver::Version::parse(required)
                .map_err(|_| PackError::new(MANIFEST_FILE, "min_engine", "expected a version such as 0.1.40"))?;
            let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).expect("engine version");
            if current.cmp_precedence(&minimum).is_lt() {
                return Err(PackError::new(MANIFEST_FILE, "min_engine", "Update TCGgym to use this game."));
            }
        }
        if rm.format != SUPPORTED_FORMAT {
            return Err(PackError::new(
                MANIFEST_FILE,
                "format",
                format!("Update TCGgym to use this game. Pack format {} is not supported (this engine reads format {SUPPORTED_FORMAT})", rm.format),
            ));
        }
        if !["own-faces", "local-folder", "player-source"].contains(&rm.art.as_str()) {
            return Err(PackError::new(
                MANIFEST_FILE,
                "art",
                "must be one of own-faces, local-folder, player-source",
            ));
        }
        if let Some(t) = &rm.title {
            if t.trim().is_empty() || t.chars().count() > MAX_TITLE_CHARS || t.chars().any(|c| c.is_control()) {
                return Err(PackError::new(MANIFEST_FILE, "title", format!("must be 1 to {MAX_TITLE_CHARS} characters of plain text")));
            }
        }
        // A ruleset that names a rules family is loaded by the family loader (see `crate::family`).
        if crate::family::names_family(ruleset_text) {
            return Game::load_family(&sorted, hash, rm, ruleset_text);
        }
        let rr: RawRuleset = parse_file(RULESET_FILE, ruleset_text)?;
        let ruleset = compile_ruleset(RULESET_FILE, rr)?;
        if ruleset.version != rm.ruleset_version {
            return Err(PackError::new(
                MANIFEST_FILE,
                "ruleset_version",
                format!("manifest says `{}` but the ruleset file is `{}`", rm.ruleset_version, ruleset.version),
            ));
        }
        let ruleset_key = shared.as_mut().map(|l| l.ruleset(ruleset_text));
        let mut cards: Vec<Arc<CardDef>> = Vec::with_capacity(after_cards);
        let mut card_index = BTreeMap::new();
        for (p, c) in &sorted[..after_cards] {
            let compile = || {
                let raw: RawCard = parse_file(p, c)?;
                compile_card(p, raw, &ruleset).map(compact)
            };
            let card = match (shared.as_mut(), ruleset_key) {
                (Some(l), Some(key)) => l.card(key, p, c, compile)?,
                _ => compile()?,
            };
            if card_index.insert(card.id.clone(), cards.len()).is_some() {
                return Err(PackError::new(p, "id", format!("duplicate card id `{}`", card.id)));
            }
            cards.push(card);
        }
        for (wi, w) in ruleset.windows.iter().enumerate() {
            if !w.skip_if_only_pass {
                continue;
            }
            if w.counter.is_some() {
                return Err(PackError::new(RULESET_FILE, format!("windows[{wi}].skip_if_only_pass"), "a window with a `counter` rule is always asked (the hand decides what is offered)"));
            }
            if let Some(c) = cards.iter().find(|c| c.effects.iter().any(|e| e.trigger == Trigger::OnResponse && e.window == Some(wi))) {
                return Err(PackError::new(
                    RULESET_FILE,
                    format!("windows[{wi}].skip_if_only_pass"),
                    format!("card `{}` responds in this window; a question skipped only when nothing can be played would show what the hand holds", c.id),
                ));
            }
        }
        let mut first_of_name = HashMap::new();
        let mut name_groups: Vec<usize> = cards.iter().enumerate().map(|(i, c)| *first_of_name.entry(c.name.as_str()).or_insert(i)).collect();
        // Format files: dated ban and restriction lists, kept apart from the ruleset.
        let mut formats: Vec<FormatDef> = Vec::new();
        // The resource variants the formats define (card index, definition), so a repeated definition is shared.
        let mut variant_specs: Vec<(usize, RawResourceVariant)> = Vec::new();
        for (p, c) in sorted.iter().filter(|(p, _)| p.starts_with("formats/")) {
            let raw: RawFormat = parse_file(p, c)?;
            let stem = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".json");
            if stem != raw.id {
                return Err(PackError::new(p, "id", format!("file name must match the format id (`{}`)", raw.id)));
            }
            if raw.version.is_empty() {
                return Err(PackError::new(p, "version", "a format needs a version"));
            }
            let known = |id: &str| card_index.contains_key(id) || (raw.partial_catalog && !id.trim().is_empty());
            for (i, b) in raw.banned.iter().enumerate() {
                if !known(b) {
                    return Err(PackError::new(p, format!("banned[{i}]"), format!("unknown card `{b}`")));
                }
            }
            if raw.effective_on.as_deref().is_some_and(|date| !is_format_date(date)) {
                return Err(PackError::new(p, "effective_on", "must be a calendar date (YYYY-MM-DD)"));
            }
            let date = raw.effective_on.as_deref();
            if raw.name.as_ref().is_some_and(|name| name.trim().is_empty()) {
                return Err(PackError::new(p, "name", "expected a format name"));
            }
            let legal_blocks = if let Some(ids) = raw.legal_blocks {
                let mut blocks = std::collections::BTreeSet::new();
                if ids.is_empty() || ids.into_iter().any(|id| id.is_empty() || id.trim() != id || !blocks.insert(id)) {
                    return Err(PackError::new(p, "legal_blocks", "list distinct, nonempty block IDs"));
                }
                Some(blocks)
            } else {
                None
            };
            for (id, day) in &raw.rotated_on {
                if id.trim().is_empty() || legal_blocks.as_ref().is_none_or(|b| b.contains(id))
                    || !is_format_date(day) || date.is_none_or(|d| day.as_str() > d)
                {
                    return Err(PackError::new(p, "rotated_on", "use an excluded block and a date on or before the format takes effect"));
                }
            }
            if date.is_none() && (!raw.dated_bans.is_empty() || !raw.banned_pairs.is_empty()) {
                return Err(PackError::new(p, "effective_on", "dated bans and pairs require a pinned format date"));
            }
            let mut banned = raw.banned;
            let mut banned_pairs = Vec::new();
            for (index, ban) in raw.dated_bans.into_iter().enumerate() {
                if !known(&ban.id) {
                    return Err(PackError::new(p, format!("dated_bans[{index}].id"), format!("unknown card `{}`", ban.id)));
                }
                if !is_format_date(&ban.from) {
                    return Err(PackError::new(p, format!("dated_bans[{index}].from"), "must be a calendar date (YYYY-MM-DD)"));
                }
                if date.is_some_and(|date| ban.from.as_str() <= date) && !banned.contains(&ban.id) {
                    banned.push(ban.id);
                }
            }
            for (index, mut pair) in raw.banned_pairs.into_iter().enumerate() {
                if !is_format_date(&pair.from) {
                    return Err(PackError::new(p, format!("banned_pairs[{index}].from"), "must be a calendar date (YYYY-MM-DD)"));
                }
                if pair.cards[0] == pair.cards[1] || pair.cards.iter().any(|id| !known(id)) {
                    return Err(PackError::new(p, format!("banned_pairs[{index}].cards"), "must name two distinct known cards"));
                }
                pair.cards.sort();
                if date.is_some_and(|date| pair.from.as_str() <= date) && !banned_pairs.contains(&pair.cards) {
                    banned_pairs.push(pair.cards);
                }
            }
            for (i, r) in raw.restricted.iter().enumerate() {
                if !known(&r.id) {
                    return Err(PackError::new(p, format!("restricted[{i}].id"), format!("unknown card `{}`", r.id)));
                }
                if r.max == 0 || r.max > MAX_DECK_COPIES {
                    return Err(PackError::new(p, format!("restricted[{i}].max"), format!("must be between 1 and {MAX_DECK_COPIES}")));
                }
            }
            if let Some(h) = &raw.rules_sha256 {
                if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(PackError::new(p, "rules_sha256", "must be 64 hexadecimal characters"));
                }
            }
            if raw.notes.iter().any(|note| note.trim().is_empty() || note.len() > 2000) || raw.notes.len() > 50 {
                return Err(PackError::new(p, "notes", "notes are nonempty texts of at most 2000 bytes, at most 50 of them"));
            }
            let mut resource_variants = Vec::new();
            for (index, v) in raw.resource_variants.iter().enumerate() {
                let f = format!("resource_variants[{index}]");
                let kind = ruleset.kinds.iter().position(|k| k.name == v.kind).ok_or_else(|| PackError::new(p, format!("{f}.kind"), format!("unknown card kind `{}`", v.kind)))?;
                if ruleset.roles.resource_deck.is_none() || ruleset.kinds[kind].start_zone != ruleset.roles.resource_deck || ruleset.attach.is_none() {
                    return Err(PackError::new(p, format!("{f}.kind"), "a resource variant needs a kind that starts in the resource deck and an attach action"));
                }
                let most = ruleset.deck_rules.kind_limits.iter().find(|l| l.kind == kind).map_or(MAX_DECK_COPIES, |l| l.max);
                if v.copies == 0 || v.copies > most {
                    return Err(PackError::new(p, format!("{f}.copies"), format!("must be between 1 and {most}")));
                }
                if v.id.trim().is_empty() || v.id.trim() != v.id || v.name.trim().is_empty() {
                    return Err(PackError::new(p, format!("{f}.id"), "a resource variant needs a nonempty id and name"));
                }
                if let Some(b) = v.attach_bonus {
                    bounded(p, format!("{f}.attach_bonus"), b)?;
                }
                if resource_variants.iter().any(|r: &ResourceVariant| r.kind == kind) {
                    return Err(PackError::new(p, format!("{f}.kind"), "a format has at most one resource variant per kind"));
                }
                let card = match card_index.get(&v.id) {
                    // the same variant may be declared by several formats (dated versions of an event), with the same definition
                    Some(&ci) if variant_specs.iter().any(|(c, spec)| *c == ci && spec == v) => ci,
                    Some(_) => return Err(PackError::new(p, format!("{f}.id"), format!("`{}` is already a card (or a different variant)", v.id))),
                    None => {
                        let ci = cards.len();
                        let card = CardDef {
                            preview: false,
                            block: None,
                            id: v.id.clone(),
                            name: v.name.clone(),
                            kind,
                            stats: vec![0; ruleset.stats.len()],
                            colors: Vec::new(),
                            traits: Vec::new(),
                            rarity: None,
                            attribute: None,
                            attributes: Vec::new(),
                            effects: Vec::new(),
                            continuous: Vec::new(),
                            flags: Vec::new(),
                            alt_names: Vec::new(),
                            any_copies: false,
                            rules: CardRules::default(),
                            text: v.text.clone(),
                            verified: None,
                            needs: Vec::new(),
                            attach_bonus: v.attach_bonus,
                            resource_first: v.first,
                            supplied_by: Some(raw.id.clone()),
                        };
                        cards.push(match (shared.as_mut(), ruleset_key) {
                            (Some(l), Some(key)) => l.variant(key, card),
                            _ => compact(card),
                        });
                        name_groups.push(ci);
                        card_index.insert(v.id.clone(), ci);
                        variant_specs.push((ci, v.clone()));
                        ci
                    }
                };
                resource_variants.push(ResourceVariant { card, kind, copies: v.copies });
            }
            formats.push(FormatDef {
                beta: raw.beta,
                notes: raw.notes,
                resource_variants,
                allow_preview: raw.allow_preview,
                name: raw.name,
                legal_blocks,
                rotated_on: raw.rotated_on,
                effective_on: raw.effective_on,
                id: raw.id,
                version: raw.version,
                banned,
                banned_pairs,
                restricted: raw.restricted.into_iter().map(|r| (r.id, r.max)).collect(),
                rules_version: raw.rules_version,
                rules_sha256: raw.rules_sha256,
            });
        }
        if let Some(df) = &ruleset.deck_rules.default_format {
            if !formats.iter().any(|f| &f.id == df) {
                return Err(PackError::new(RULESET_FILE, "deck_rules.default_format", format!("unknown format `{df}` (there is no formats/{df}.json)")));
            }
        }
        for (i, b) in ruleset.deck_rules.banned.iter().enumerate() {
            if !card_index.contains_key(b) {
                return Err(PackError::new(RULESET_FILE, format!("deck_rules.banned[{i}]"), format!("unknown card `{b}`")));
            }
        }
        let mut decks: Vec<Deck> = Vec::new();
        for (p, c) in sorted.iter().filter(|(p, _)| p.starts_with("decks/")) {
            let deck = compile_deck(p, c, &decks, &cards, &card_index, &ruleset, &formats)?;
            decks.push(deck);
        }
        let any_continuous = cards.iter().any(|c| !c.continuous.is_empty());
        let any_continuous_flag = cards.iter().any(|c| c.continuous.iter().any(|k| k.flag.is_some()));
        let any_attack_limit = cards.iter().any(|c| c.continuous.iter().any(|k| k.attack.is_some()));
        let any_play_rested = cards.iter().any(|c| c.continuous.iter().any(|k| k.play_rested.is_some()));
        let any_turn_log = cards.iter().any(|c| {
            c.effects.iter().any(|e| {
                e.conditions.iter().any(cond_reads_turn)
                    || e.actions.iter().any(|b| match b {
                        Block::Check { conditions } | Block::If { conditions, .. } | Block::May { conditions, .. } => conditions.iter().any(cond_reads_turn),
                        _ => false,
                    })
            }) || c.continuous.iter().any(|k| k.conditions.iter().any(cond_reads_turn))
        });
        let any_set_base = cards.iter().any(|c| c.continuous.iter().any(|k| k.set_base.is_some()));
        let any_hand_continuous = cards.iter().any(|c| c.continuous.iter().any(|k| k.in_hand));
        let trigger_mask = cards.iter().flat_map(|c| c.effects.iter()).fold(0u64, |m, e| m | e.trigger.bit());
        let any_negate = ruleset.flags.iter().any(|f| f.meaning == FlagMeaning::EffectsNegated);
        let any_attack_cost = ruleset.flags.iter().any(|f| f.meaning == FlagMeaning::AttackCost);
        let any_negate_rule = cards.iter().any(|c| c.continuous.iter().any(|k| k.negate.is_some()) || c.effects.iter().any(|e| e.actions.iter().any(|b| matches!(b, Block::PlayerRule { rule: PlayerRule::NegateTriggers(_), .. }))));
        // The optional board layout (display data only): not part of the pack hash, so changing it never breaks saves.
        let layout = match files.iter().find(|(p, _)| p == crate::layout::LAYOUT_FILE) {
            Some((p, text)) => Some(crate::layout::parse_layout(p, text, &ruleset)?),
            None => None,
        };
        let card_face = match files.iter().find(|(p, _)| p == crate::card_face::CARD_FACE_FILE) {
            Some((p, text)) => Some(crate::card_face::parse_card_face(p, text, &ruleset)?),
            None => None,
        };
        let art_source = match files.iter().find(|(p, _)| p == crate::art_source::ART_SOURCE_FILE) {
            Some((p, text)) => {
                if rm.art == "own-faces" {
                    return Err(PackError::new(p, "", "a pack that draws its own faces (`art`: `own-faces` in the manifest) cannot have an art source; use `local-folder` or `player-source`"));
                }
                Some(crate::art_source::parse_art_source(p, text)?)
            }
            None => None,
        };
        let table = CardTable { cards: Arc::new(cards), index: Arc::new(card_index), name_groups: Arc::new(name_groups) };
        let table = match shared {
            Some(l) => l.table(table),
            None => table,
        };
        Ok(Game {
            family: None,
            layout,
            card_face,
            art_source,
            trigger_mask,
            any_negate,
            any_attack_cost,
            any_negate_rule,
            any_continuous,
            any_continuous_flag,
            any_attack_limit,
            any_play_rested,
            any_turn_log,
            any_set_base,
            any_hand_continuous,
            manifest: Manifest {
                online_rooms: rm.declared(rm.online_rooms),
                life_tiebreaks: rm.declared(rm.life_tiebreaks),
                game: rm.game,
                format: rm.format,
                pack_id: rm.pack_id,
                pack_version: rm.pack_version,
                ruleset_version: rm.ruleset_version,
                rules_source: rm.rules_source,
                license: rm.license,
                art: rm.art,
                title: rm.title,
                unofficial: rm.unofficial,
            },
            source: Arc::new(Source::new(cards_hash, &sorted[after_cards..])),
            ruleset,
            cards: table.cards,
            card_index: table.index,
            name_groups: table.name_groups,
            decks,
            formats,
            pack_hash: format!("{hash:016x}"),
        })
    }
}

/// Check a deck file against the pack's cards, ruleset and formats.
fn compile_deck(
    p: &str,
    c: &str,
    decks: &[Deck],
    cards: &[Arc<CardDef>],
    card_index: &BTreeMap<String, usize>,
    ruleset: &Ruleset,
    formats: &[FormatDef],
) -> Result<Deck, PackError> {
    let raw: RawDeck = parse_file(p, c)?;
    let stem = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".json");
    if stem != raw.id {
        return Err(PackError::new(p, "id", format!("file name must match the deck id (`{}`)", raw.id)));
    }
    if decks.iter().any(|d| d.id == raw.id) {
        return Err(PackError::new(p, "id", "duplicate deck id"));
    }
    // Count copies per card with a map and check limits before expanding anything,
    // so a huge `count` cannot ask for memory.
    let mut counts: BTreeMap<usize, u64> = BTreeMap::new();
    let mut size: u64 = 0;
    // A leader's exact kind counts move the deck size bounds by the difference from the ruleset's limits for those kinds.
    let (mut min_size, mut max_size) = (ruleset.deck_rules.min_size as i64, ruleset.deck_rules.max_size as i64);
    let primary_unit_def = raw.cards.iter().filter_map(|e| card_index.get(&e.id).copied()).find(|&ci| ruleset.roles.primary_unit.is_some() && ruleset.kinds[cards[ci].kind].start_zone == ruleset.roles.primary_unit);
    if let Some(ld) = primary_unit_def {
        for &(k, want) in &cards[ld].rules.kind_counts {
            if let Some(l) = ruleset.deck_rules.kind_limits.iter().find(|l| l.kind == k) {
                min_size += want as i64 - l.min as i64;
                max_size += want as i64 - l.max as i64;
            }
        }
    }
    let (min_size, max_size) = (min_size.max(0) as u64, max_size.max(0) as u64);
    for (i, entry) in raw.cards.iter().enumerate() {
        let Some(&ci) = card_index.get(&entry.id) else {
            return Err(PackError::new(p, format!("cards[{i}].id"), format!("unknown card `{}`", entry.id)));
        };
        if let Some(fid) = &cards[ci].supplied_by {
            return Err(PackError::new(p, format!("cards[{i}].id"), format!("`{}` is added by the format `{fid}`; list plain {} cards instead", entry.id, ruleset.kinds[cards[ci].kind].name)));
        }
        // a card whose text lifts the limit (rule 5-1-2-4) is bound only by the deck size
        let copy_limit = if cards[ci].any_copies { MAX_DECK_COPIES } else { ruleset.deck_rules.copies_of(cards[ci].kind) };
        if entry.count == 0 || entry.count > copy_limit {
            return Err(PackError::new(p, format!("cards[{i}].count"), format!("copies must be 1..={copy_limit}")));
        }
        if !cards[ci].needs.is_empty() {
            return Err(PackError::new(
                p,
                format!("cards[{i}].id"),
                format!(
                    "card `{}` needs a building block the engine lacks and cannot be in a deck (missing: {}). If you meant a block the engine has, check the spelling against docs/FORMAT_V0.md",
                    entry.id,
                    cards[ci].needs.join(", ")
                ),
            ));
        }
        // The same card may appear in two entries: check total copies too.
        let n = counts.entry(ci).or_insert(0);
        *n += entry.count as u64;
        if *n > copy_limit as u64 {
            return Err(PackError::new(p, format!("cards[{i}].count"), format!("more than {copy_limit} copies of `{}`", cards[ci].id)));
        }
        size += entry.count as u64;
        if size > max_size {
            return Err(PackError::new(p, "cards", format!("deck has more than {max_size} cards; this ruleset (and its primary unit's rules) needs {min_size} to {max_size}")));
        }
    }
    // Banned cards (the ruleset's list, then the deck's format).
    for (i, entry) in raw.cards.iter().enumerate() {
        if ruleset.deck_rules.banned.contains(&entry.id) {
            return Err(PackError::new(p, format!("cards[{i}].id"), format!("card `{}` is banned by the ruleset", entry.id)));
        }
    }
    let resolved_format = raw.format.clone().or_else(|| ruleset.deck_rules.default_format.clone());
    if let Some(fid) = &resolved_format {
        let Some(fmt) = formats.iter().find(|f| &f.id == fid) else {
            return Err(PackError::new(p, "format", format!("unknown format `{fid}` (there is no formats/{fid}.json)")));
        };
        for [first, second] in &fmt.banned_pairs {
            if [first, second].iter().all(|id| card_index.get(*id).is_some_and(|i| counts.contains_key(i))) {
                return Err(PackError::new(p, "cards", format!("cards `{first}` and `{second}` cannot be in the same deck in format `{}` (version {})", fmt.id, fmt.version)));
            }
        }
        for (i, entry) in raw.cards.iter().enumerate() {
            if fmt.banned.contains(&entry.id) {
                return Err(PackError::new(p, format!("cards[{i}].id"), format!("card `{}` is banned in format `{}` (version {})", entry.id, fmt.id, fmt.version)));
            }
            // A restriction counts the way copies count: by name when the ruleset counts copies by name
            // (every printing with the restricted card's name shares it), by card number otherwise.
            let by_name = ruleset.deck_rules.copies_by_name;
            let ci = card_index[&entry.id];
            if let Some(reason) = fmt.block_error(&cards[ci]) {
                return Err(PackError::new(p, format!("cards[{i}].id"), reason));
            }
            for (rid, max) in &fmt.restricted {
                let Some(&restricted_index) = card_index.get(rid) else { continue };
                let same = |other: &str| if by_name { cards[card_index[other]].name == cards[restricted_index].name } else { other == rid };
                if !same(&entry.id) {
                    continue;
                }
                let have: u64 = raw.cards.iter().filter(|e| same(&e.id)).map(|e| e.count as u64).sum();
                if have > *max as u64 {
                    let what = if by_name { format!("card `{rid}` (and every printing named `{}`)", cards[ci].name) } else { format!("card `{rid}`") };
                    return Err(PackError::new(p, format!("cards[{i}].count"), format!("{what} is restricted to {max} in format `{}` (version {})", fmt.id, fmt.version)));
                }
            }
        }
    }
    // Copy limits by card name: printings with the same name share the limit.
    if ruleset.deck_rules.copies_by_name {
        let mut by_name: BTreeMap<&str, u64> = BTreeMap::new();
        for (ci, n) in &counts {
            if cards[*ci].any_copies {
                continue;
            }
            let limit = ruleset.deck_rules.copies_of(cards[*ci].kind) as u64;
            let have = by_name.entry(cards[*ci].name.as_str()).or_insert(0);
            *have += *n;
            if *have > limit {
                return Err(PackError::new(p, "cards", format!("more than {limit} copies of the name `{}` (copy limits count by name in this ruleset)", cards[*ci].name)));
            }
        }
    }
    // Colours must match the leader's.
    if ruleset.deck_rules.colors_match_primary_unit {
        let primary_unit_zone = ruleset.roles.primary_unit;
        let primary_unit = counts.keys().find(|ci| ruleset.kinds[cards[**ci].kind].start_zone.is_some() && ruleset.kinds[cards[**ci].kind].start_zone == primary_unit_zone);
        if let Some(&lci) = primary_unit {
            let lcolors = &cards[lci].colors;
            for (ci, _) in &counts {
                let cc = &cards[*ci].colors;
                if *ci != lci && !cc.is_empty() && !cc.iter().any(|c| lcolors.contains(c)) {
                    return Err(PackError::new(
                        p,
                        "cards",
                        format!("card `{}` has colours {:?}, none of which is a colour of the leader `{}` ({:?})", cards[*ci].id, cc, cards[lci].id, lcolors),
                    ));
                }
            }
        }
    }
    // The leader's own deck rules (rules 5-1-2, 1-3-1): which library cards may be in the deck, and exact kind counts.
    let primary_unit_zone = ruleset.roles.primary_unit;
    let lrules = counts.keys().find(|ci| primary_unit_zone.is_some() && ruleset.kinds[cards[**ci].kind].start_zone == primary_unit_zone).map(|&lci| &cards[lci].rules);
    if let Some(lr) = lrules.filter(|r| !r.is_empty()) {
        for (ci, _) in &counts {
            let sz = ruleset.kinds[cards[*ci].kind].start_zone;
            if sz.is_some() && sz != Some(ruleset.roles.library) {
                continue;
            }
            let only_ok = lr.deck_only.as_ref().is_none_or(|f| f.matches_def_with(cards, ruleset, *ci));
            let not_ok = !lr.deck_not.iter().any(|f| f.matches_def_with(cards, ruleset, *ci));
            if !only_ok || !not_ok {
                return Err(PackError::new(p, "cards", format!("card `{}` may not be in a deck whose primary unit's rules exclude it", cards[*ci].id)));
            }
        }
        for &(k, want) in &lr.kind_counts {
            let have: u64 = counts.iter().filter(|(ci, _)| cards[**ci].kind == k).map(|(_, c)| *c).sum();
            if have != want as u64 {
                return Err(PackError::new(p, "cards", format!("deck has {have} cards of kind `{}`; its primary unit's rules need exactly {want}", ruleset.kinds[k].name)));
            }
        }
    }
    for l in &ruleset.deck_rules.kind_limits {
        if lrules.is_some_and(|r| r.kind_counts.iter().any(|(k, _)| *k == l.kind)) {
            continue;
        }
        let have: u64 = counts.iter().filter(|(ci, _)| cards[**ci].kind == l.kind).map(|(_, c)| *c).sum();
        if have < l.min as u64 || have > l.max as u64 {
            return Err(PackError::new(
                p,
                "cards",
                format!("deck has {have} cards of kind `{}`; this ruleset needs {} to {}", ruleset.kinds[l.kind].name, l.min, l.max),
            ));
        }
    }
    if size < min_size {
        return Err(PackError::new(p, "cards", format!("deck has {size} cards; this ruleset (and its primary unit's rules) needs {min_size} to {max_size}")));
    }
    let mut list = Vec::with_capacity(size as usize);
    for entry in &raw.cards {
        let ci = card_index[&entry.id];
        for _ in 0..entry.count {
            list.push(ci);
        }
    }
    // A format's resource variants take the place of plain resource cards, first in the deck list (the resource deck is
    // dealt from the top, in list order).
    if let Some(fmt) = resolved_format.as_ref().and_then(|fid| formats.iter().find(|f| &f.id == fid)) {
        for v in &fmt.resource_variants {
            let mut swapped = 0;
            list.retain(|&ci| {
                if swapped < v.copies && cards[ci].kind == v.kind && cards[ci].supplied_by.is_none() {
                    swapped += 1;
                    false
                } else {
                    true
                }
            });
            for _ in 0..swapped {
                list.insert(0, v.card);
            }
        }
    }
    Ok(Deck { id: raw.id, name: raw.name, cards: list, format: resolved_format })
}

/// A `duration` field of `bonus` and `grant-flag` (default `end-of-turn`).
fn duration_ref(file: &str, f: &str, d: Option<&str>) -> Result<BonusDuration, PackError> {
    match d {
        None => Ok(BonusDuration::EndOfTurn),
        Some(x) => BonusDuration::parse(x).ok_or_else(|| {
            PackError::new(
                file,
                join(f, "duration"),
                format!("unknown duration `{x}` (use `end-of-turn`, `until-end-of-battle`, `until-your-next-turn`, `end-of-your-next-turn`, `end-of-opponent-next-turn` or `owner-next-refresh`)"),
            )
        }),
    }
}

/// Add one data file to a pack hash.
fn hash_file(hash: &mut u64, path: &str, text: &str) {
    fnv1a(hash, path.as_bytes());
    fnv1a(hash, &[0]);
    if path == MANIFEST_FILE {
        fnv1a(hash, manifest_for_hash(text).as_bytes());
    } else {
        fnv1a(hash, text.as_bytes());
    }
    fnv1a(hash, &[0]);
}

/// A compiled card for keeping. Cloning gives every list its exact size; the lists built while compiling have spare room.
fn compact(card: CardDef) -> Arc<CardDef> {
    #[allow(clippy::redundant_clone)]
    Arc::new(card.clone())
}

/// What `Game::with_decks` needs of the files a pack came from: all but the cards, which are most of the text.
#[derive(Debug)]
pub(crate) struct Source {
    /// The pack hash after the card files.
    cards_hash: u64,
    /// The remaining data files, in hash order. A pack of a rules family keeps its cards too.
    files: Vec<(String, String)>,
}

impl Source {
    fn new(cards_hash: u64, files: &[&(String, String)]) -> Source {
        Source { cards_hash, files: files.iter().map(|f| (*f).clone()).collect() }
    }
}

#[derive(Clone)]
struct CardTable {
    cards: Arc<Vec<Arc<CardDef>>>,
    index: Arc<BTreeMap<String, usize>>,
    name_groups: Arc<Vec<usize>>,
}

struct SharedCard {
    ruleset: usize,
    text: String,
    card: Arc<CardDef>,
}

/// Loads several packs and keeps one copy of what they have in common. Releases and formats of a game mostly differ in a few
/// files, so each distinct card is compiled once. Every pack is still checked in full: the result equals `Game::load`.
#[derive(Default)]
pub struct Loader {
    /// Rulesets seen, without their default format (cards do not depend on it).
    rulesets: Vec<String>,
    /// Compiled cards by file path.
    cards: HashMap<String, Vec<SharedCard>>,
    /// Resource variants, which come from format files.
    variants: Vec<(usize, String, Arc<CardDef>)>,
    tables: Vec<CardTable>,
}

impl Loader {
    /// `Game::load`, sharing cards with the packs this loader has already loaded.
    pub fn load(&mut self, files: &[(String, String)]) -> Result<Game, PackError> {
        Game::load_shared(files, Some(self))
    }

    fn ruleset(&mut self, text: &str) -> usize {
        let mut value: Value = serde_json::from_str(text).unwrap_or_default();
        if let Some(rules) = value.get_mut("deck_rules").and_then(Value::as_object_mut) {
            rules.remove("default_format");
        }
        let value = value.to_string();
        self.rulesets.iter().position(|r| *r == value).unwrap_or_else(|| {
            self.rulesets.push(value);
            self.rulesets.len() - 1
        })
    }

    fn card(
        &mut self,
        ruleset: usize,
        path: &str,
        text: &str,
        compile: impl FnOnce() -> Result<Arc<CardDef>, PackError>,
    ) -> Result<Arc<CardDef>, PackError> {
        if let Some(known) = self.cards.get(path).and_then(|v| v.iter().find(|c| c.ruleset == ruleset && c.text == text)) {
            return Ok(known.card.clone());
        }
        let card = compile()?;
        self.cards.entry(path.into()).or_default().push(SharedCard { ruleset, text: text.into(), card: card.clone() });
        Ok(card)
    }

    fn variant(&mut self, ruleset: usize, card: CardDef) -> Arc<CardDef> {
        // A variant is a few plain words and numbers, so its printed form tells two apart.
        let key = format!("{card:?}");
        if let Some((_, _, known)) = self.variants.iter().find(|(r, k, _)| *r == ruleset && *k == key) {
            return known.clone();
        }
        let card = compact(card);
        self.variants.push((ruleset, key, card.clone()));
        card
    }

    fn table(&mut self, table: CardTable) -> CardTable {
        let same = |t: &CardTable| t.cards.len() == table.cards.len() && t.cards.iter().zip(table.cards.iter()).all(|(a, b)| Arc::ptr_eq(a, b));
        if let Some(known) = self.tables.iter().find(|t| same(t)) {
            return known.clone();
        }
        self.tables.push(table.clone());
        table
    }
}

impl Game {
    /// This game with more deck files (`decks/<id>.json`), as if the pack had held them when it was loaded: the same checks and
    /// the same pack hash. The cards are shared, not compiled again.
    pub fn with_decks(&self, added: &[(String, String)]) -> Result<Game, PackError> {
        if let Some((p, _)) = added.iter().find(|(p, _)| !p.starts_with("decks/") || !p.ends_with(".json")) {
            return Err(PackError::new(p, "", "expected a deck file (decks/<id>.json)"));
        }
        if self.family.is_some() {
            let mut files = self.source.files.clone();
            files.extend_from_slice(added);
            return Game::load(&files);
        }
        let old = self.source.files.partition_point(|(p, _)| p.starts_with("decks/"));
        // The decks of a game are in the order of their files.
        let mut files: Vec<(&(String, String), Option<&Deck>)> = self.source.files[..old].iter().zip(self.decks.iter().map(Some)).collect();
        files.extend(added.iter().map(|f| (f, None)));
        files.sort_by(|a, b| a.0.0.cmp(&b.0.0));
        let mut hash = self.source.cards_hash;
        let mut decks: Vec<Deck> = Vec::with_capacity(files.len());
        for ((p, c), known) in &files {
            hash_file(&mut hash, p, c);
            decks.push(match known {
                Some(d) if decks.iter().any(|x| x.id == d.id) => return Err(PackError::new(p, "id", "duplicate deck id")),
                Some(d) => (*d).clone(),
                None => compile_deck(p, c, &decks, &self.cards, &self.card_index, &self.ruleset, &self.formats)?,
            });
        }
        for (p, c) in &self.source.files[old..] {
            hash_file(&mut hash, p, c);
        }
        let mut source = Source { cards_hash: self.source.cards_hash, files: files.iter().map(|(f, _)| (*f).clone()).collect() };
        source.files.extend_from_slice(&self.source.files[old..]);
        Ok(Game { decks, source: Arc::new(source), pack_hash: format!("{hash:016x}"), ..self.clone() })
    }
}

// ---------------------------------------------------------------- packs of a rules family

const STUB_KIND: &str = "card";

impl Game {
    /// Load a pack whose ruleset names a rules family. The family owns the rules, so the ruleset file holds
    /// only `id`, `version`, `players` and `family`; the rest of the engine sees an ordinary `Game` whose
    /// `ruleset` is a small placeholder (one deck zone, no actions) and whose `family` carries the options.
    /// The deck must be exactly the 52 cards of a standard deck, each once.
    fn load_family(sorted: &[&(String, String)], hash: u64, rm: RawManifest, ruleset_text: &str) -> Result<Game, PackError> {
        let value: serde_json::Value = parse_file(RULESET_FILE, ruleset_text)?;
        let obj = value.as_object().ok_or_else(|| PackError::new(RULESET_FILE, "", "the ruleset must be a JSON object"))?;
        for k in obj.keys() {
            if !["id", "version", "players", "family"].contains(&k.as_str()) {
                return Err(PackError::new(RULESET_FILE, k.clone(), "a ruleset that names a rules family holds only `id`, `version`, `players` and `family`"));
            }
        }
        let text_of = |k: &str| -> Result<String, PackError> {
            obj.get(k).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| PackError::new(RULESET_FILE, k, "must be a non-empty string"))
        };
        let (id, version) = (text_of("id")?, text_of("version")?);
        let family = crate::family::FamilySetup::parse(&obj["family"]).map_err(|m| PackError::new(RULESET_FILE, "family", m))?;
        let players = obj.get("players").and_then(|v| v.as_u64()).unwrap_or(2);
        if players != family.players() as u64 {
            return Err(PackError::new(RULESET_FILE, "players", format!("the `{}` family is played by {} players", family.name(), family.players())));
        }
        if version != rm.ruleset_version {
            return Err(PackError::new(MANIFEST_FILE, "ruleset_version", format!("manifest says `{}` but the ruleset file is `{version}`", rm.ruleset_version)));
        }
        let stub = serde_json::json!({
            "id": id, "version": version, "players": players,
            "stats": [{"name": "cost", "min": 0}], "max_actions_per_turn": 1,
            "zones": [{"name": "deck", "visibility": "hidden", "ordered": true}, {"name": "hand", "visibility": "owner"}, {"name": "discard", "visibility": "public"}, {"name": "table", "visibility": "public", "restable": true}],
            "counters": [{"name": "mana", "initial": 0, "min": 0}],
            "roles": {"library": "deck", "hand": "hand", "trash": "discard", "board": "table"},
            "kinds": [{"name": STUB_KIND, "play_to": "discard"}],
            "deck_rules": {"min_size": 52, "max_size": 52, "max_copies": 1},
            "setup": [], "phases": [{"name": "play", "allow": ["play-card"]}],
            "actions": [{"kind": "play", "name": "play-card", "from": "hand", "pay": "mana", "cost_stat": "cost"}],
            "end": {"loss": [], "deck_out": "lose", "turn_limit": {"turns": 100000, "tiebreak_counter": "mana"}}
        });
        let rr: RawRuleset = parse_file(RULESET_FILE, &stub.to_string())?;
        let ruleset = compile_ruleset(RULESET_FILE, rr)?;
        let mut cards: Vec<Arc<CardDef>> = Vec::new();
        let mut card_index = BTreeMap::new();
        for (p, c) in sorted.iter().filter(|(p, _)| p.starts_with("cards/")) {
            let v: serde_json::Value = parse_file(p, c)?;
            let o = v.as_object().ok_or_else(|| PackError::new(p, "", "a card file must be a JSON object"))?;
            for k in o.keys() {
                if !["id", "name", "rank", "suit", "text"].contains(&k.as_str()) {
                    return Err(PackError::new(p, k.clone(), "unknown field (a card of this family has `id`, `name`, `rank`, `suit` and optional `text`)"));
                }
            }
            let cid = o.get("id").and_then(|x| x.as_str()).unwrap_or("");
            family.check_card(cid, o.get("rank"), o.get("suit")).map_err(|(f, m)| PackError::new(p, f, m))?;
            let mut raw = serde_json::json!({"id": cid, "name": o.get("name").cloned().unwrap_or(serde_json::Value::Null), "kind": STUB_KIND});
            if let Some(t) = o.get("text") {
                raw["text"] = t.clone();
            }
            let raw: RawCard = parse_file(p, &raw.to_string())?;
            let card = compile_card(p, raw, &ruleset)?;
            if card_index.insert(card.id.clone(), cards.len()).is_some() {
                return Err(PackError::new(p, "id", format!("duplicate card id `{}`", card.id)));
            }
            cards.push(compact(card));
        }
        family.check_deck_cards(&cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>()).map_err(|m| PackError::new("cards", "", m))?;
        let mut decks: Vec<Deck> = Vec::new();
        for (p, c) in sorted.iter().filter(|(p, _)| p.starts_with("decks/")) {
            let raw: RawDeck = parse_file(p, c)?;
            let stem = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".json");
            if stem != raw.id {
                return Err(PackError::new(p, "id", format!("file name must match the deck id (`{}`)", raw.id)));
            }
            if decks.iter().any(|d| d.id == raw.id) {
                return Err(PackError::new(p, "id", "duplicate deck id"));
            }
            if raw.format.is_some() {
                return Err(PackError::new(p, "format", "a deck of this family has no format"));
            }
            let mut list = Vec::new();
            for (i, e) in raw.cards.iter().enumerate() {
                let Some(&ci) = card_index.get(&e.id) else {
                    return Err(PackError::new(p, format!("cards[{i}].id"), format!("unknown card `{}`", e.id)));
                };
                if e.count != 1 {
                    return Err(PackError::new(p, format!("cards[{i}].count"), "every card appears once"));
                }
                if list.contains(&ci) {
                    return Err(PackError::new(p, format!("cards[{i}].id"), format!("card `{}` is listed twice", e.id)));
                }
                list.push(ci);
            }
            if list.len() != cards.len() {
                return Err(PackError::new(p, "cards", format!("the deck must hold all {} cards, once each", cards.len())));
            }
            decks.push(Deck { id: raw.id, name: raw.name, cards: list, format: None });
        }
        if decks.is_empty() {
            return Err(PackError::new("decks", "", "a pack needs at least one deck (decks/<id>.json)"));
        }
        Ok(Game {
            family: Some(family),
            layout: None,
            card_face: None,
            art_source: None,
            trigger_mask: 0,
            any_negate: false,
            any_attack_cost: false,
            any_negate_rule: false,
            any_continuous: false,
            any_continuous_flag: false,
            any_attack_limit: false,
            any_play_rested: false,
            any_turn_log: false,
            any_set_base: false,
            any_hand_continuous: false,
            manifest: Manifest {
                online_rooms: rm.declared(rm.online_rooms),
                life_tiebreaks: rm.declared(rm.life_tiebreaks),
                game: rm.game,
                format: rm.format,
                pack_id: rm.pack_id,
                pack_version: rm.pack_version,
                ruleset_version: rm.ruleset_version,
                rules_source: rm.rules_source,
                license: rm.license,
                art: rm.art,
                title: rm.title,
                unofficial: rm.unofficial,
            },
            // The deck list is part of the family's rules, so an added deck needs the whole pack again.
            source: Arc::new(Source::new(0, sorted)),
            ruleset,
            name_groups: Arc::new((0..cards.len()).collect()),
            cards: Arc::new(cards),
            card_index: Arc::new(card_index),
            decks,
            formats: Vec::new(),
            pack_hash: format!("{hash:016x}"),
        })
    }
}
