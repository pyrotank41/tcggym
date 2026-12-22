//! Compiled, validated form of a pack. Names from the data files are resolved to
//! indices here, so the running game never looks up strings.

use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Contents visible to the owner only; others see a count.
    Owner,
    /// Contents visible to everyone.
    Public,
    /// Contents visible to nobody; everyone sees a count.
    Hidden,
}

#[derive(Clone, Debug)]
pub struct ZoneDef {
    pub name: String,
    pub capacity: Option<u32>,
    pub visibility: Visibility,
    pub ordered: bool,
    pub restable: bool,
    /// If set, this zone is a "damage zone" (life as cards): damage dealt to its owner moves
    /// cards off the top of it. See `DamageZone`.
    pub damage: Option<DamageZone>,
}

/// A zone marked as a damage zone. When its owner is dealt damage, that many cards leave the
/// top of the zone (position 0) for the zone `to`; with `triggers` the card's `on-taken` effects
/// are queued. Damage with the zone empty eliminates the owner.
#[derive(Clone, Copy, Debug)]
pub struct DamageZone {
    pub to: usize,
    pub triggers: bool,
    pub check_in: Option<usize>,
    /// If set, a taken card whose owner chooses to use its `on-taken` effect is first moved (face up)
    /// to this public zone, so the effect is revealed only when it is used.
    pub reveal_to: Option<usize>,
    pub finish_to: Option<usize>,
    /// A card added to this zone face up (by an effect) is treated as being in an open area: it stays face up when an
    /// effect ends (rule 3-10-2-1). Moves into this zone by `move` never leave a card face up.
    pub face_up_open: bool,
}

#[derive(Clone, Debug)]
pub struct CounterDef {
    pub name: String,
    pub initial: i64,
    pub min: i64,
    pub max: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Roles {
    pub library: usize,
    pub hand: usize,
    pub trash: usize,
    pub board: usize,
    /// The public zone that holds a player's designated primary unit, if any.
    pub primary_unit: Option<usize>,
    /// The separate resource deck zone (cards that enter play by a schedule and return to it), if any.
    pub resource_deck: Option<usize>,
    /// A second place cards of a kind can be played to besides the board: its cards are units for
    /// activated abilities, continuous effects and turn triggers, but never attack, never carry attached cards and are
    /// not attacked.
    pub support_zone: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct KindDef {
    pub name: String,
    pub play_to: usize,
    pub enters_rested: bool,
    /// Zone the cards of this kind start the game in (default: the library).
    pub start_zone: Option<usize>,
}

#[derive(Clone, Debug)]
pub enum Step {
    Shuffle { zone: usize },
    /// Move cards from `from` to `to`. `schedule` rules override the per-seat count on matching turns;
    /// `cap` stops the step once the destination (plus the cards attached to units) holds that many.
    Draw { from: usize, to: usize, count: Vec<u32>, schedule: Vec<SchedRule>, cap: Option<u32> },
    /// Setup only: move cards from the top of the library to the damage zone.
    FillDamage { fill: BufferFill },
    Unrest { zone: usize },
    AddCounter { counter: usize, amount: i64 },
    CopyCounter { from: usize, to: usize },
    ExpireBonuses,
    /// Return the attached cards of units to their owner's pool zone: of every player's units, or
    /// (`active_only`) only of the units of the player whose phase is running.
    ReturnAttached { active_only: bool },
    /// Setup only: decide who moves first (a seeded flip, or the decision of a declared seat).
    FirstPlayer { mode: FirstMode },
    /// Setup only: each player, once, in order starting with the first player, may return their
    /// hand to the library, shuffle, and draw the same number of cards.
    Mulligan,
    /// Setup only, after `first-player`: the effects of the Leaders that read "at the start of the game" are processed, the player who
    /// chose first or second (see `first-player`) first, each player's in the order they choose (rule 5-2-1-5-1).
    StartEffects,
}

/// A per-seat, per-turn override of how many cards a `draw` step moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedRule {
    pub seat: SeatSel,
    /// That seat's own turn number (1 is its first); 0 means every turn.
    pub turn: u32,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferFill {
    Fixed(u32),
    PrimaryUnitStat(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstMode {
    Flip,
    /// A seeded flip decides which seat chooses; that seat then answers "who goes first" (rules 5-2-1-4, 5-2-1-5).
    /// While the question is open the setup task's `pos` is the choosing seat plus one (0 before the flip).
    FlipChoice,
    Choice { seat: usize },
}

#[derive(Clone, Debug)]
pub struct Phase {
    pub name: String,
    pub auto: Vec<Step>,
    pub allow: Vec<usize>,
}

#[derive(Clone, Debug)]
pub enum ActionDef {
    Play { name: String, from: usize, pay: Pay, cost_stat: usize },
    Attack { name: String, stat: usize, hit: PlayerHit, defence: i64, rules: AttackRules },
    /// Attach a card from the pool zone to one of your units for a stat bonus per attached card.
    Attach { name: String, pool: usize, stat: usize, bonus: i64, max_per_unit: u32, rules: AttachRules },
    /// Start an `activate` ability of one of your units (cost paid at once, then the effect runs).
    Activate { name: String },
}

/// How a cost in cards or counters is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pay {
    /// Lower a counter by the cost.
    Counter(usize),
    /// Tire that many untired cards of a zone (the engine tires the first ones in zone order).
    Rest(usize),
}

/// What happens when two units fight and how an attack may be aimed.
#[derive(Clone, Debug)]
pub struct AttackRules {
    /// Only opposing board units matching this filter (kind, stats, tired, attached) may be attacked.
    pub target_filter: Option<Filter>,
    /// Only units matching this filter may attack (kind, stats, attached; they must be untired anyway).
    pub attacker_filter: Option<Filter>,
    /// The player may be attacked directly.
    pub target_player: bool,
    /// The opposing primary unit may be attacked (when the ruleset has one).
    pub target_primary_unit: bool,
    /// A unit that arrived on the board this turn may not attack unless it has a haste flag.
    pub fresh_units_wait: bool,
    pub on_tie: TieRule,
    /// A battle may destroy the attacking unit.
    pub attacker_destroyable: bool,
    /// A battle may destroy units at all (false: the power is only compared).
    pub destroys: bool,
}

impl Default for AttackRules {
    fn default() -> AttackRules {
        AttackRules {
            target_filter: None,
            attacker_filter: None,
            target_player: true,
            target_primary_unit: true,
            fresh_units_wait: false,
            on_tie: TieRule::DestroyBoth,
            attacker_destroyable: true,
            destroys: true,
        }
    }
}

/// Who is destroyed when the attacker's power equals the defender's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TieRule {
    DestroyBoth,
    DestroyNone,
    /// The defender is destroyed, the attacker survives.
    AttackerSurvives,
    /// The attacker is destroyed, the defender survives.
    DefenderSurvives,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachRules {
    /// The bonus counts only during the turn of the unit's owner.
    pub owner_turn_only: bool,
    /// Only untired pool cards may be attached.
    pub from_ready: bool,
    /// Attached cards come back tired when they return to the pool.
    pub returns_rested: bool,
}

/// What a successful attack on a player does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerHit {
    /// Reduce a counter by the attack stat (less any counter bonus).
    Counter(usize),
    /// If the attack stat reaches `defence` plus the counter bonus, deal this much damage to the
    /// damage zone.
    Damage(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    SelfSide,
    Opponent,
    Any,
}

/// Any-of / all-of / not tests on a set of words (traits, colours, names, attribute words).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TagTest {
    pub any: Vec<String>,
    pub all: Vec<String>,
    pub not: Vec<String>,
}

impl TagTest {
    pub fn is_empty(&self) -> bool {
        self.any.is_empty() && self.all.is_empty() && self.not.is_empty()
    }
    /// `has(word)` says whether the card carries the word.
    pub fn test(&self, has: impl Fn(&str) -> bool) -> bool {
        (self.any.is_empty() || self.any.iter().any(|w| has(w)))
            && self.all.iter().all(|w| has(w))
            && !self.not.iter().any(|w| has(w))
    }
}

/// Any-of / all-of / not tests on keyword flags (indices into `Ruleset::flags`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlagTest {
    pub any: Vec<usize>,
    pub all: Vec<usize>,
    pub not: Vec<usize>,
}

impl FlagTest {
    pub fn is_empty(&self) -> bool {
        self.any.is_empty() && self.all.is_empty() && self.not.is_empty()
    }
    pub fn test(&self, has: impl Fn(usize) -> bool) -> bool {
        (self.any.is_empty() || self.any.iter().any(|&f| has(f))) && self.all.iter().all(|&f| has(f)) && !self.not.iter().any(|&f| has(f))
    }
}

/// A card filter written as data: side, kind, zones, stat comparisons, state flags, and any-of /
/// all-of / not tests on traits, colours, names, the attribute word and keyword flags.
#[derive(Clone, Debug)]
pub struct Filter {
    pub side: Side,
    pub kind: Option<usize>,
    /// Zone searched (default: the board role).
    pub zone: usize,
    /// More zones searched besides `zone` (a filter may name several).
    pub extra_zones: Vec<usize>,
    pub stats: Vec<(usize, Op, i64)>,
    pub rested: Option<bool>,
    pub attached: Option<bool>,
    /// The number of cards attached to the card compared with a number ("that has 2 or more DON!! cards given"); at least one is
    /// always required (the loader then also sets `attached`).
    pub attached_count: Option<(Op, i64)>,
    /// The card lies face up (`true`) or face down (`false`) in a hidden zone (a damage zone's face-up cards).
    pub face_up: Option<bool>,
    pub traits: TagTest,
    pub colors: TagTest,
    pub names: TagTest,
    pub attributes: TagTest,
    pub flags: FlagTest,
    /// The card's name contains any of these words (ASCII case ignored); empty tests nothing.
    pub name_contains: Vec<String>,
    /// Any of the card's types (traits) contains any of these words (ASCII case ignored); empty tests nothing.
    pub trait_contains: Vec<String>,
    /// None of the card's types contains any of these words (ASCII case ignored): "that do not have a type including X"; empty tests nothing.
    pub no_trait_contains: Vec<String>,
    /// The effect's own source card is not a candidate ("other than this card").
    pub exclude_source: bool,
    /// Only the effect's own source card can match (a condition on "this card").
    pub only_source: bool,
    /// More kinds besides `kind`: the card is of any of them (`kind` must then be set too).
    pub extra_kinds: Vec<usize>,
    /// Comparisons of the printed ("base") value of a stat, before any effect.
    pub base_stats: Vec<(usize, Op, i64)>,
    /// Comparisons of a stat (its current value) with a number read from the position.
    pub stat_vs: Vec<(usize, Op, Amount)>,
    /// The card has (`true`) or lacks (`false`) an effect with one of these triggers.
    pub has_trigger: Vec<(Trigger, bool)>,
    /// The card has at least two colours (`true`) or at most one (`false`).
    pub multicolored: Option<bool>,
    /// The card has no text at all (`true`: no effect, continuous effect, keyword flag or extra name) or has some (`false`).
    pub no_text: Option<bool>,
    /// Alternatives: besides the rest of the filter, the card must match at least one of these (each with its own zones and
    /// card tests): "your Characters or [Name]".
    pub either: Vec<Filter>,
    /// A test against the card the effect remembers ("that card", by its printed data): "a different colour than the returned
    /// Character", "the same card name as the trashed card", "other than that Character". Outside an effect, or with no card
    /// remembered, `same_name` and `other_colors` match nothing and `not` matches every card.
    pub that_card: Option<ThatRel>,
    /// The card's current value of a stat compared with the number of cards attached to it ("a cost equal to the number of DON!!
    /// cards given to it"): `(stat, op)` reads `stat op attached`.
    pub attached_vs: Vec<(usize, Op)>,
}

/// How a card must relate to the card the effect remembers (`Filter::that_card`); every part set must hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThatRel {
    /// The card has a card name that card has (extra names included).
    pub same_name: bool,
    /// The card shares no colour with that card.
    pub other_colors: bool,
    /// The card is not that card.
    pub not: bool,
}

/// An amount multiplied by a count: `times` is `floor(by / every)` ("+1000 for every 2 cards in your trash").
#[derive(Clone, Debug)]
pub struct Scale {
    pub by: Amount,
    pub every: i64,
}

/// A number read from the position: for conditions that compare two counts, filters that compare a stat with a
/// count, and amounts scaled by a count. Sides are relative to the effect's controller.
#[derive(Clone, Debug)]
pub enum Amount {
    Value(i64),
    /// The number of cards matching the filter (targeting restrictions do not apply to counting).
    Cards(Filter),
    /// The number of cards attached to the cards matching the filter.
    Attached(Filter),
    Sum(Vec<Amount>),
    /// The number the effect remembers (a counted pick, a `set-number`, a chosen number); 0 when there is none or outside an effect.
    Number,
    /// The total of the current values of a stat over the cards matching the filter ("the total cost of your Characters").
    Total(Filter, usize),
    /// How many different card names the cards matching the filter have ("each of your Characters with a different card name").
    Names(Filter),
    /// The printed value of a stat of the card the effect remembers ("per 1 cost on the revealed card"); 0 when there is none.
    ThatCard(usize),
}

/// Does `hay` contain `needle`, ignoring ASCII case?
pub fn contains_ci(hay: &str, needle: &str) -> bool {
    hay.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
}

impl Filter {
    pub fn new(side: Side, zone: usize) -> Filter {
        Filter {
            side,
            kind: None,
            zone,
            extra_zones: Vec::new(),
            stats: Vec::new(),
            rested: None,
            attached: None,
            attached_count: None,
            traits: TagTest::default(),
            colors: TagTest::default(),
            names: TagTest::default(),
            attributes: TagTest::default(),
            flags: FlagTest::default(),
            name_contains: Vec::new(),
            trait_contains: Vec::new(),
            no_trait_contains: Vec::new(),
            exclude_source: false,
            only_source: false,
            extra_kinds: Vec::new(),
            base_stats: Vec::new(),
            stat_vs: Vec::new(),
            has_trigger: Vec::new(),
            multicolored: None,
            no_text: None,
            face_up: None,
            either: Vec::new(),
            that_card: None,
            attached_vs: Vec::new(),
        }
    }
    /// The filter tests nothing about the card itself (only where it is): every card in its zones matches.
    pub fn tests_no_card(&self) -> bool {
        self.kind.is_none()
            && self.stats.is_empty()
            && self.rested.is_none()
            && self.attached.is_none()
            && self.face_up.is_none()
            && self.traits.is_empty()
            && self.colors.is_empty()
            && self.names.is_empty()
            && self.attributes.is_empty()
            && self.flags.is_empty()
            && self.name_contains.is_empty()
            && self.trait_contains.is_empty()
            && self.no_trait_contains.is_empty()
            && !self.exclude_source
            && !self.only_source
            && self.base_stats.is_empty()
            && self.stat_vs.is_empty()
            && self.has_trigger.is_empty()
            && self.multicolored.is_none()
            && self.no_text.is_none()
            && self.either.is_empty()
            && self.that_card.is_none()
            && self.attached_vs.is_empty()
    }
    /// The kind test (`kind` and `extra_kinds`).
    pub fn kind_ok(&self, kind: usize) -> bool {
        self.kind.is_none_or(|k| k == kind || self.extra_kinds.contains(&kind))
    }
    /// The tests on printed data added in all-cards wave 1 (base stats, triggers, colour count).
    pub fn printed_ok(&self, game: &Game, c: &CardDef) -> bool {
        self.printed_ok_rs(&game.ruleset, c, |s| c.stats[s])
    }
    pub fn printed_ok_rs(&self, rs: &Ruleset, c: &CardDef, base: impl Fn(usize) -> i64) -> bool {
        self.card_tests(rs, c, base, |trigger| c.effects.iter().any(|effect| effect.trigger == trigger))
    }
    pub fn card_tests(&self, rs: &Ruleset, c: &CardDef, base: impl Fn(usize) -> i64, has_trigger: impl Fn(Trigger) -> bool) -> bool {
        self.base_stats.iter().all(|&(s, op, val)| op.test(base(s).max(rs.stat_mins[s]), val))
            && self.has_trigger.iter().all(|&(trigger, expected)| has_trigger(trigger) == expected)
            && self.multicolored.is_none_or(|m| (c.colors.len() >= 2) == m)
            && self.no_text.is_none_or(|n| c.has_no_text() == n)
    }
    /// The name test, counting the extra names a card is also treated as having.
    pub fn names_ok(&self, c: &CardDef) -> bool {
        self.names.test(|w| c.name == w || c.alt_names.iter().any(|a| a == w))
    }
    pub fn has_zone(&self, z: usize) -> bool {
        self.zone == z || self.extra_zones.contains(&z)
    }
    pub fn zones(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.zone).chain(self.extra_zones.iter().copied())
    }
    /// The parts of the filter that depend only on the card's printed data (kind, base stats, words,
    /// printed flags): what can be said about a card nobody has seen.
    pub fn matches_def(&self, game: &Game, def: usize) -> bool {
        self.matches_def_with(&game.cards, &game.ruleset, def)
    }
    /// `matches_def` given the cards and the ruleset (while a pack loads).
    pub fn matches_def_with(&self, cards: &[Arc<CardDef>], rs: &Ruleset, def: usize) -> bool {
        let c = &cards[def];
        self.kind_ok(c.kind)
            && self.stats.iter().all(|&(s, op, val)| op.test(c.stats[s].max(rs.stat_mins[s]), val))
            && self.printed_ok_rs(rs, c, |s| c.stats[s])
            && self.traits.test(|w| c.traits.iter().any(|t| t == w))
            && self.colors.test(|w| c.colors.iter().any(|t| t == w))
            && self.names_ok(c)
            && self.attributes.test(|w| c.attributes.iter().any(|a| a == w))
            && self.flags.test(|f| c.flags.contains(&f))
            && self.contains_ok(c)
            && (self.either.is_empty() || self.either.iter().any(|a| a.matches_def_with(cards, rs, def)))
    }
    /// The "contains" tests on the printed name and types.
    pub fn contains_ok(&self, c: &CardDef) -> bool {
        (self.name_contains.is_empty() || self.name_contains.iter().any(|w| contains_ci(&c.name, w) || c.alt_names.iter().any(|a| contains_ci(a, w))))
            && (self.trait_contains.is_empty() || self.trait_contains.iter().any(|w| c.traits.iter().any(|t| contains_ci(t, w))))
            && !self.no_trait_contains.iter().any(|w| c.traits.iter().any(|t| contains_ci(t, w)))
    }
}

/// How many cards a selector picks and how: "up to N" (`min` 0) or "exactly N" (`min` = `max`).
/// One question per pick; the player may stop once `min` picks are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub min: u32,
    pub max: u32,
    /// Remember how many picked cards the block acted on (moved away, K.O.'d, rested, ...) as the effect's number ("for every card
    /// trashed", "the same number of cards"); read by the amount `number`.
    pub count: bool,
    /// Each picked card must have a card name no card picked before in this selection has ("with different card names").
    pub distinct: bool,
    /// Each picked card must be of a kind (Leader, Character, ...) no card picked before in this selection is of ("select your
    /// Leader and 1 Character": a Leader and a Character, never two Characters).
    pub distinct_kinds: bool,
    /// The picked cards' current values of the stat add up to at most this ("with a total power of 4000 or less"); the effect's
    /// number keeps the running total while the picks go on.
    pub total: Option<(usize, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chooser {
    SelfPlayer,
    Opponent,
    Random,
    All,
}

#[derive(Clone, Debug)]
pub struct Selector {
    pub filter: Filter,
    pub chooser: Chooser,
    /// With `Some`, the chooser picks several cards one at a time (see [`Pick`]); with `None` the
    /// selector works as before (one card, all of them, or one at random).
    pub pick: Option<Pick>,
}

/// A redirect option of a window: the responder may change the target of the action that opened
/// the window to one of their own units matching `filter` (once per action).
#[derive(Clone, Debug)]
pub struct RedirectDef {
    pub filter: Filter,
    /// Parsed for pack compatibility only; no longer read. The card under attack is never offered as its own redirect target (CR 10-1-4-1).
    pub allow_current_board_target: bool,
    /// The new target is rested (so it must be untired).
    pub rest: bool,
    /// Most redirects per action.
    pub limit: u32,
}

/// A counter-by-discarding option of a window: discard a card from `from` (to the zone `to`);
/// the sum of its `stat` (and `second_stat`) values is added to the defence of the target.
#[derive(Clone, Debug)]
pub struct DiscardCounter {
    pub from: usize,
    pub to: usize,
    pub stat: usize,
    pub second_stat: Option<usize>,
    pub unit_recipients: bool,
}

/// Who is asked to respond in a response window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Responders {
    /// The opponents of the player who took the action, in turn order.
    Opponents,
    /// The player whose card or seat the action targets; if it has no target, the opponents.
    Defender,
    /// The player who took the action (the attacker may respond too).
    Actor,
}

/// A response window: after the action `after`, the `responders` may each play a card from
/// zone `from` (paying `cost_stat` of the card from counter `pay`) whose card file has an
/// `on-response` effect for this window, or pass. See `docs/FORMAT_V0.md`.
#[derive(Clone, Debug)]
pub struct WindowDef {
    pub name: String,
    /// The action that opens the window (for a nested window: the action of its parent).
    pub after: usize,
    pub responders: Responders,
    pub from: usize,
    pub pay: Pay,
    pub cost_stat: usize,
    pub redirect: Option<RedirectDef>,
    pub counter: Option<DiscardCounter>,
    /// The window is skipped (nobody is asked) when the attacker cannot be blocked.
    pub skip_if_unblockable: bool,
    pub finish_if_battle_interrupted: bool,
    /// The window closes as soon as its redirect is used (one block per battle: nobody is asked again).
    pub close_after_redirect: bool,
    /// Nobody is asked when the only option is Pass (the window has no response cards at all, so asking could never
    /// depend on a hidden card: the loader checks that no card responds in it and that it has no counter rule).
    pub skip_if_only_pass: bool,
    /// A nested window: it opens only when a response card is played in the window `parent`, and
    /// at most `limit` windows deep.
    pub nested: Option<Nested>,
}

#[derive(Clone, Copy, Debug)]
pub struct Nested {
    pub parent: usize,
    pub limit: u32,
}

/// Most windows that may be open inside one another.
pub const MAX_WINDOW_DEPTH: u32 = 4;

#[derive(Clone, Debug)]
pub struct LossCond {
    pub counter: usize,
    pub at_or_below: i64,
}

#[derive(Clone, Debug)]
pub struct TurnLimit {
    pub turns: u32,
    pub tiebreak: Tiebreak,
}

/// What decides a game that reaches the turn limit (the highest value wins).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tiebreak {
    Counter(usize),
    /// The number of cards in a zone.
    ZoneSize(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerOrder {
    /// Several triggers queued by one event keep the documented order.
    Fixed,
    /// The player they belong to chooses the order.
    Choose,
}

/// Whose triggers resolve first when one event queues effects of several players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerPriority {
    /// The group queued last resolves first (the documented rule of earlier milestones).
    Fixed,
    /// The turn player's triggers resolve before the others', whatever the order they were queued in.
    TurnPlayerFirst,
}

#[derive(Clone, Debug)]
pub struct DeckRules {
    pub min_size: u32,
    pub max_size: u32,
    pub max_copies: u32,
    /// Per card kind: the fewest and most cards of that kind a deck holds (and, optionally, a copy
    /// limit for cards of that kind that replaces `max_copies`).
    pub kind_limits: Vec<KindLimit>,
    /// Every card with colours must share at least one colour with the deck's primary unit.
    pub colors_match_primary_unit: bool,
    /// Copy limits count cards by name (printings with the same name share the limit).
    pub copies_by_name: bool,
    /// Card ids that may not be in a deck.
    pub banned: Vec<String>,
    /// The format a deck is checked against when its file names none (a format id).
    pub default_format: Option<String>,
}

#[derive(Clone, Debug)]
pub struct KindLimit {
    pub kind: usize,
    pub min: u32,
    pub max: u32,
    pub max_copies: Option<u32>,
}

impl DeckRules {
    /// The most copies of a card of `kind` a deck may hold.
    pub fn copies_of(&self, kind: usize) -> u32 {
        self.kind_limits.iter().find(|l| l.kind == kind).and_then(|l| l.max_copies).unwrap_or(self.max_copies)
    }
}

/// What a keyword flag on a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagMeaning {
    /// May attack in the turn it arrived.
    Haste,
    /// Windows with `skip_if_unblockable` are skipped for its attacks.
    Unblockable,
    /// Its hit on a player or primary unit deals twice the damage.
    DoubleHit,
    /// Cards it takes from a damage zone leave play at once, with no trigger.
    DiscardDamageCards,
    /// The unit cannot attack.
    CannotAttack,
    /// The unit cannot be chosen to block (a redirect target).
    CannotBlock,
    /// A battle never destroys the unit.
    CannotBeDestroyedInBattle,
    /// Effects (a `remove` block) cannot destroy the unit; a battle still can.
    CannotBeDestroyedByEffects,
    /// Effects of opposing players cannot pick the unit, and it cannot be attacked.
    CannotBeTargeted,
    /// May attack units (never a player or a leader) in the turn it arrived.
    HasteUnits,
    /// May also attack board units that the attack rule's target filter refuses (for example untired ones).
    AttackAnyUnit,
    /// A keyword with no rule of its own (filters and the interface look at it).
    Keyword,
    /// The card stays rested when its owner's refresh would set it active (`unrest` steps skip it); a lasting grant of such a flag
    /// is used up by that refresh.
    SkipRefresh,
    /// Effects of the owner's opponents cannot destroy the unit (a `remove` of theirs does not offer it).
    CannotBeDestroyedByOpponentEffects,
    /// Effects of the owner's opponents cannot make the unit leave its zone (their `remove` and `move` blocks do not offer it).
    CannotLeaveByOpponentEffects,
    /// Nothing can rest the unit: effects, costs, attacking, blocking (rule 1-3-3; open question 50).
    CannotBeRested,
    /// Effects of the owner's opponents cannot rest the unit.
    CannotBeRestedByOpponentEffects,
    /// The card cannot be played by an effect (`play` blocks do not offer it), only by a play action ("this card in your hand cannot
    /// be played by effects"). Printed on the card; read wherever the card lies.
    NoPlayByEffect,
    /// The card's own effects are invalid (rule 8-2): its triggered and activated effects do not activate, its continuous effects
    /// and printed keyword flags do not apply. Only given as a status for a while (`grant-flag`); flags other effects gave it stay
    /// (8-2-4), and effects that already resolved stay (8-2-3).
    EffectsNegated,
    /// A granted attribute (the flag's `attribute`): while the card has the flag (only given for a while, `grant-flag`) it counts as
    /// a card with that attribute for every filter that tests attributes ("gains the <Slash> attribute during this turn").
    Attribute,
    /// An additional cost payable before an attack can be declared.
    AttackCost,
}

#[derive(Clone, Debug)]
pub struct FlagDef {
    pub name: String,
    pub meaning: FlagMeaning,
    /// With meaning `attribute`: the attribute the flag gives.
    pub attribute: Option<String>,
    /// With meaning `attack-cost-discard`: how many hand cards the attack costs.
    pub amount: Option<u32>,
    pub attack_cost: Option<Cost>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatSel {
    Seat(usize),
    FirstPlayer,
    NotFirstPlayer,
    All,
}

/// Restrictions on a seat's early turns.
#[derive(Clone, Debug)]
pub struct TurnRule {
    pub seat: SeatSel,
    /// That seat's own turn number (1 is its first turn); 0 means every turn.
    pub turn: u32,
    /// The seat skips draw steps that take a card from the library to the hand.
    pub no_draw: bool,
    /// The seat may not attack.
    pub no_attack: bool,
}

/// Who counts as an opponent of a player (for `who: opponent`, attacks and conditions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpponentRule {
    /// Every other player still in the game, in turn order starting after the player.
    AllOthers,
    /// Only the next player still in the game in turn order.
    NextSeat,
}

/// Largest number of players a ruleset may declare.
pub const MAX_PLAYERS: u32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DamageBatching {
    #[default]
    AllAtOnce,
    PerPoint,
}

#[derive(Clone, Debug)]
pub struct Ruleset {
    pub id: String,
    pub version: String,
    /// Number of players (2 to `MAX_PLAYERS`); seat 0 moves first, then seats in order.
    pub players: usize,
    pub opponents: OpponentRule,
    pub stats: Vec<String>,
    /// Lowest allowed value per stat, indexed like `stats`.
    pub stat_mins: Vec<i64>,
    pub stat_highest: Vec<bool>,
    pub stat_fixed_zero: Vec<bool>,
    /// Most play and attack actions the active player may take in one turn.
    pub max_actions_per_turn: u32,
    pub zones: Vec<ZoneDef>,
    pub counters: Vec<CounterDef>,
    pub roles: Roles,
    pub kinds: Vec<KindDef>,
    pub deck_rules: DeckRules,
    pub setup: Vec<Step>,
    pub phases: Vec<Phase>,
    pub actions: Vec<ActionDef>,
    pub windows: Vec<WindowDef>,
    pub loss: Vec<LossCond>,
    pub turn_limit: TurnLimit,
    pub trigger_order: TriggerOrder,
    pub fixed_point_conditions: bool,
    pub order_phase_expiries: bool,
    pub shuffle_start_effect_decks: bool,
    /// Which player's triggers resolve first when one event queues triggers of both.
    pub trigger_priority: TriggerPriority,
    /// Index of the attach action, if the ruleset declares one.
    pub attach: Option<usize>,
    /// The damage zone, if one is declared.
    pub damage_zone: Option<usize>,
    /// Keyword flags cards may carry.
    pub flags: Vec<FlagDef>,
    pub turn_rules: Vec<TurnRule>,
    /// The opponents' deck lists are secret (observations do not name them).
    pub secret_decks: bool,
    /// When running out of library cards loses.
    pub deck_out: DeckOutRule,
    /// What taking the last card of a damage zone does.
    pub last_damage: LastDamage,
    /// When a unit kind is played to a full board, the player chooses one of their units to send to this
    /// zone and the card enters (instead of the play being refused).
    pub replace_on_play: Option<usize>,
    /// The zones with a capacity that the replace rule covers (default: the board only).
    pub replace_zones: Vec<usize>,
    /// Replacing a unit is rule processing: no leave trigger fires for the unit that is sent away.
    pub replace_silent: bool,
    pub select_protected: bool,
    pub select_before_resolving: bool,
    /// A card an effect moves from one secret zone to another (library to hand, say) is revealed: it lies face up in its
    /// new zone, so everyone knows what it is, until it moves.
    pub reveal_secret_moves: bool,
    pub reveal_ordered_hand_moves: bool,
    /// A card revealed by an effect or by a secret-to-secret move turns face down again once the effect has finished
    /// (rule 11-2-2), unless it lies in a damage zone that is `face_up_open`.
    pub reveal_ends_with_effect: bool,
    pub scoped_reveals: bool,
    pub reveal_ends_with_cost: bool,
    pub self_move_trigger_public_destination: bool,
    /// Most task steps (effect steps, window and battle steps, automatic answers) one `apply` may run. When a
    /// pack's effects loop past it the game ends in a draw with the reason `loop`.
    pub max_effect_steps: u32,
    /// An "exactly N" pick from a zone the opponent cannot see may always be answered with "none" (so the
    /// owner can decline without showing how many cards matched). The question is asked either way.
    pub may_choose_none_from_hidden: bool,
    /// Triggers set off while an effect resolves (or while its cost is paid) wait until that effect has resolved, and
    /// after the triggered effects already waiting to start (rules 8-6-3, 8-6-1, 8-6-1-1). Off: they resolve at once.
    pub wait_for_effect: bool,
    /// A battle ends in steps: the effects set off in its damage step resolve first, then its `on-battle-end` effects,
    /// and only then do battle-long bonuses and grants end (rules 7-1-4, 7-1-5-1 to 7-1-5-4, 8-6-2). Off: battle-long
    /// effects end as soon as the damage is dealt, before any of those effects resolve.
    pub resolve_battle_in_steps: bool,
    /// Damage of 2 or more is dealt one point at a time: the card taken by each point, and the [Trigger]-like effect it may
    /// set off, is handled before the next card is taken (rules 4-6-2-2, 7-1-4-1-1-3, 8-6-2-1). Effects set off meanwhile
    /// still wait until all the damage is dealt (8-6-2). Off: every card is taken first, then each is asked about in order.
    pub damage_batching: DamageBatching,
    pub dealer_reactions_before_taken: bool,
}

/// When a player loses for running out of library cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckOutRule {
    /// Only when they must draw from an empty library.
    OnDraw,
    /// As soon as the library has no cards left.
    OnEmpty,
}

/// What happens when damage takes the last card of a damage zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastDamage {
    /// The damage goes on: if the same damage event still has a card to take from the empty zone, the
    /// owner loses (a double hit on one card left is lost).
    Lose,
    /// The rest of that damage event is lost: only damage dealt to an already empty zone loses.
    SurviveOnLast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    SelfPlayer,
    Opponent,
    /// Every player still in the game, the acting player first, then in turn order.
    EachPlayer,
    /// The next player still in the game after the acting player.
    NextPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
    Ne,
}

impl Op {
    pub fn test(self, a: i64, b: i64) -> bool {
        match self {
            Op::Lt => a < b,
            Op::Le => a <= b,
            Op::Eq => a == b,
            Op::Ge => a >= b,
            Op::Gt => a > b,
            Op::Ne => a != b,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Cond {
    Counter { counter: usize, op: Op, value: i64, who: Who },
    ZoneCount { zone: usize, op: Op, value: i64, who: Who },
    /// It is the turn of the effect's controller (`mine`) or of someone else (not `mine`).
    Turn { mine: bool },
    /// The number of cards attached to the effect's source card.
    Attached { op: Op, value: i64 },
    /// The number of cards that match a filter (sides relative to the effect's controller).
    Count { filter: Filter, op: Op, value: i64 },
    /// The effect's own card is tired (`rested`) or untired (not `rested`).
    Rested { rested: bool },
    /// The effect's own card arrived on the field during this turn ("if this Character was played on this turn").
    PlayedThisTurn,
    /// Two numbers read from the position compared (`left op right`).
    Compare { left: Amount, op: Op, right: Amount },
    /// Holds if every condition of at least one of the lists holds ("if A or B").
    Any(Vec<Vec<Cond>>),
    /// It is the controller's turn and the number of turns they have started (this one included) compares with `value` ("if it is
    /// your second turn or later").
    OwnTurnNumber { op: Op, value: i64 },
    /// The card the effect remembers ("that card", "the revealed card") matches the filter's tests on printed data. Only in a
    /// `check` block (it needs the effect's memory); false with no card remembered.
    ThatCard(Filter),
    /// The printed value of `stat` on the card the effect remembers equals the number the controller chose ("if the revealed card
    /// has the chosen cost"). Only in a `check` block; false with no card or no number.
    ThatCardNumber { stat: usize },
    /// The card the effect remembers is in play (in a unit zone): "if you do" after playing that card. Only in a `check` block.
    ThatCardInPlay,
    /// The card the effect remembers is no longer in a unit zone (written `{"cond": "that-card-in-play", "is": false}`): "if you do"
    /// after a K.O. or a removal of that card. Only in a `check` block.
    ThatCardGone,
    ThatCardInZone { zone: usize },
    /// The nearest pending attack is aimed at a unit matching the filter, read as it is now ("when this Leader attacks your opponent's
    /// Leader": the target declared, rule 7-1-1). Only in an effect's own conditions, a `check` or an `if` (it needs the battle).
    AttackTarget(Filter),
    /// Something happened earlier in this turn (rule 6-1: a turn; the record is cleared when the next turn begins): an Event matching
    /// the filter was activated by a player on the filter's side (`activated`), a card matching it was K.O.'d (`ko`), or the
    /// effect's own card fought a battle against a card matching it (`battled`, the battle having reached its end, rule 7-1-5).
    /// The filter reads printed data; its side is relative to the effect's controller.
    ThisTurn { kind: MarkKind, filter: Filter },
}

impl Cond {
    pub(crate) fn uses_chosen_card(&self) -> bool {
        matches!(self, Self::ThatCard(_) | Self::ThatCardNumber { .. } | Self::ThatCardInPlay | Self::ThatCardGone | Self::ThatCardInZone { .. })
    }
}

/// When the blocks of a `delayed` block run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DelayedAt {
    /// The end of the turn (rule 6-6-1-2).
    EndOfTurn,
    /// The end of the battle in progress (rule 7-1-5-2); nothing is kept when no battle is under way.
    EndOfBattle,
    /// The start of the next Main Phase of the effect's controller (`SelfPlayer`) or of their first opponent (`Opponent`), the first one
    /// after the turn in which the effect was made (rule 6-5-1).
    MainStart(Who),
}

/// What a player's record of the turn holds (`Cond::ThisTurn`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Revealed,
    /// A one-shot card (an Event) was activated from the hand by the record's player.
    Activated,
    /// A card of the record's player was K.O.'d.
    Destroyed,
    /// A unit of the record's player fought a battle (`unit`) against another player's card (`other`, the card's owner).
    Battled,
    /// A card left the record's player's hand for their trash by an effect or a cost (not by a rule).
    HandTrashed,
}

/// A rule a player is bound by for a while (`player-rule` block).
#[derive(Clone, Debug)]
pub enum PlayerRule {
    /// The player cannot play cards matching the filter (by an action or by an effect) from the zones `from` (empty: any zone).
    NoPlay { filter: Filter, from: Vec<usize>, allow_free_effects: bool },
    /// The player's own effects (and their costs) cannot move their damage-zone cards to their hand ("you cannot add Life cards to
    /// your hand using your own effects").
    NoBufferToHand,
    /// The player's own effects cannot make them draw ("you cannot draw cards using your own effects"); the draw of the Draw Phase
    /// and draws an opponent's effect makes are not barred.
    NoDraw,
    /// The player's effects of cards of kind `by_kind` (any kind with `None`) cannot set their resource cards in the attach pool
    /// active ("you cannot set DON!! cards as active using Character effects"; a card placed active from the resource deck is placed,
    /// not set active, rule 3-9-3).
    NoReadyResources { by_kind: Option<usize> },
    /// The player's units cannot be chosen as a redirect target (cannot block); with a filter, only units matching it when they would
    /// block (their values then, rule 10-1-4).
    NoBlock(Option<Filter>),
    /// A replacement effect on the player's cards for a while (rule 8-1-3-4): when one of their cards matching the filter (card
    /// tests) would leave the field the way `instead_of` (a replacement trigger) names, they may trash `discard` cards from their
    /// hand instead.
    Replace { instead_of: Trigger, filter: Filter, discard: u32, snapshot: bool },
    /// "The next time you play <filter> from your hand during this turn, the cost will be reduced by `amount`": the play action's cost
    /// of the next matching card played from the hand is lowered, and that play (by the action or an effect) uses the rule up.
    NextPlayCost { filter: Filter, amount: i64 },
    /// The player's units matching `attacker` cannot attack cards matching `target` ("this Leader cannot attack your opponent's
    /// Characters with a base cost of 7 or less during this turn", rule 1-3-1). Sides are relative to the player bound.
    NoAttack { attacker: Filter, target: Filter },
    /// The effects of the player's cards with one of these triggers are negated for a while ("Your opponent's [On Play] effects are
    /// negated until the end of your opponent's next turn", rule 8-2-1-1).
    NegateTriggers(Vec<Trigger>),
}

/// How long a `bonus` lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BonusDuration {
    /// Until the `expire-bonuses` step (the end of the turn in the usual rulesets).
    EndOfTurn,
    /// Until the battle (the attack that opened the response window the effect runs in, or that the effect
    /// fired on) is over. With no battle pending when it is applied it has no effect.
    EndOfBattle,
    /// Until the start of the controller's next turn (`until-your-next-turn`): it ends at the `expire-bonuses` step of that turn.
    UntilYourNextTurn,
    /// Until the end of the controller's next turn (`end-of-your-next-turn`).
    EndOfYourNextTurn,
    /// Until the end of the next turn of the controller's (first) opponent (`end-of-opponent-next-turn`).
    EndOfOpponentNextTurn,
    /// Until the card's owner has passed their next refresh (`owner-next-refresh`): for a status such as "does not become active
    /// in the next Refresh Phase", which the refresh step consumes.
    OwnerNextRefresh,
    /// For as long as the card stays on the field (`while-on-field`): it ends only when the card leaves the field (its temporary
    /// values are cleared then, rule 3-1-6). Provisional reading of a one-shot effect that names no duration (open question 51).
    WhileOnField,
    EndPhase,
    EndPhaseOfYourNextTurn,
    EndPhaseOfOpponentTurn,
}

impl BonusDuration {
    /// The duration's name in card files.
    pub fn name(self) -> &'static str {
        match self {
            BonusDuration::EndOfTurn => "end-of-turn",
            BonusDuration::EndOfBattle => "until-end-of-battle",
            BonusDuration::UntilYourNextTurn => "until-your-next-turn",
            BonusDuration::EndOfYourNextTurn => "end-of-your-next-turn",
            BonusDuration::EndOfOpponentNextTurn => "end-of-opponent-next-turn",
            BonusDuration::OwnerNextRefresh => "owner-next-refresh",
            BonusDuration::WhileOnField => "while-on-field",
            BonusDuration::EndPhase => "end-phase",
            BonusDuration::EndPhaseOfYourNextTurn => "end-phase-of-your-next-turn",
            BonusDuration::EndPhaseOfOpponentTurn => "end-phase-of-opponent-turn",
        }
    }
    /// Parse a duration name (`None` for an unknown one).
    pub fn parse(s: &str) -> Option<BonusDuration> {
        [
            BonusDuration::EndOfTurn,
            BonusDuration::EndOfBattle,
            BonusDuration::UntilYourNextTurn,
            BonusDuration::EndOfYourNextTurn,
            BonusDuration::EndOfOpponentNextTurn,
            BonusDuration::OwnerNextRefresh,
            BonusDuration::WhileOnField,
            BonusDuration::EndPhase,
            BonusDuration::EndPhaseOfYourNextTurn,
            BonusDuration::EndPhaseOfOpponentTurn,
        ]
        .into_iter()
        .find(|d| d.name() == s)
    }
    /// Does it last past the end of the current turn?
    pub fn is_lasting(self) -> bool {
        !matches!(self, BonusDuration::EndOfTurn | BonusDuration::EndOfBattle)
    }
}

/// Whose stat a `set-base` copies ("becomes the same as ...'s power"): read when the block resolves (rule 8-1-4-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyFrom {
    /// The leader of the effect controller's (first) opponent.
    OpponentPrimaryUnit,
    /// The card an earlier step chose ("the selected Character").
    ThatCard,
    /// The unit making the nearest pending attack.
    AttackingUnit,
    /// A pick of exactly two cards: each takes the other's base value ("swap the base power of the selected Characters with each
    /// other"), read when the second card is picked.
    EachOther,
}

#[derive(Clone, Debug)]
pub enum BonusTarget {
    SelfCard,
    /// Units picked with a selector (the old `chosen-ally` is a selector for your own board).
    Chosen(Selector),
    /// The unit the nearest pending attack is aimed at (nothing if it is aimed at a player).
    AttackedUnit,
    /// The unit that is making the nearest pending attack.
    AttackingUnit,
    /// The card an earlier step of this effect acted on ("that card"); nothing if there is none.
    ThatCard,
}

#[derive(Clone, Debug)]
pub enum Block {
    /// With `up_to` the player may stop before each card (rule 4-5-4: one `how-many` question per card, 0 or 1).
    /// With `amount` the count is that number read when the block starts (`count` is then ignored): "draw cards equal to ...".
    Draw { count: u32, who: Who, up_to: bool, amount: Option<Amount> },
    /// With `amount` (only the effect's `number`): "trash the same number of cards from your hand".
    Discard { count: u32, who: Who, random: bool, amount: Option<Amount> },
    BlindHand { count: u32, opponent_owns: bool, discard: bool, reorder: bool },
    /// Reduce a counter, or (without `counter`) deal damage to the damage zone.
    Damage { counter: Option<usize>, amount: i64, who: Who },
    Remove { sel: Selector },
    /// Invoke a one-shot card's primary effect (chosen), or a revealed hand card's taken effect (remembered).
    Invoke { main: Option<Selector> },
    /// Move a card matching the selector to a zone (on top of it if `top`, else at the end). With `order` (to the end of the library,
    /// from public zones) each owner then puts their moved cards in the order they choose (rules 3-1-7, 3-1-8).
    /// With `also` (an ordered move only) a second pick follows the first ("place up to 1 X and up to 1 Y at the bottom of the owner's
    /// deck in any order"), and the cards of both are ordered together.
    Move { sel: Selector, to: usize, top: bool, face_up: bool, order: bool, private: bool, reveal: bool, remember_count: bool, also: Option<Box<Selector>> },
    /// Turn chosen cards of a damage zone face up (`up`) or face down.
    TurnFace { sel: Selector, up: bool },
    /// The players `who` names are bound by a rule for a while (kept on the player; the rule is read from this block).
    PlayerRule { rule: PlayerRule, who: Who, duration: BonusDuration },
    /// A unit's base value of a stat becomes `value` for a while (rules 4-9-2, 4-9-2-1: with several, the highest applies).
    SetBase { stat: usize, value: i64, target: BonusTarget, duration: BonusDuration, copy: Option<CopyFrom> },
    /// "Select up to 1 of ...": pick a card and only remember it ("the selected card", "that card" for a later step).
    /// With `keep` the picked card is also added to the picks a later `play` of source `picked` plays ("choose up to 1 A and up to 1 B;
    /// play 1 card and play the other card rested"): the picks of such blocks are kept until that play (or the end of the effect), and a
    /// card kept is not offered again.
    Select { sel: Selector, keep: bool },
    /// Move the effect's own card, if it is in a unit zone other than the leader zone (on the field), to a zone. With `from`: only
    /// while the card lies in that zone of its controller instead ("add this card to your hand" from the trash).
    MoveSelf { to: usize, top: bool, from: Option<usize> },
    /// Tire (`rested`) or ready (not `rested`) the chosen unit.
    SetRest { sel: Selector, rested: bool },
    /// Tire or ready the effect's own card (a unit).
    SetRestSelf { rested: bool },
    /// Give up to `count` cards of the attach pool (only tired ones with `rested_only`) to the chosen unit, as the
    /// attach action does but by effect (it does not count against the action limit).
    /// With `any_state` the cards may be active or tired: the controller first chooses how many of them are the active ones
    /// (`how-many` question, `Opt::Mode(k)` is k active cards; nothing is asked when the pool leaves no choice).
    Give { sel: Selector, count: u32, rested_only: bool, active_only: bool, any_state: bool, up_to: bool },
    /// "Give up to `count` (total) of your currently given DON!! cards to 1 of your Characters": the controller chooses the unit (the
    /// selector, one card), then up to `count` times one card already attached to another unit of theirs, which moves to it (still
    /// given). The unit is "that card" afterwards.
    MoveGiven { sel: Selector, count: u32 },
    /// Tire (`rested`) or ready (not `rested`) up to `count` cards of the attach pool of each player `who` names. With `up_to` the
    /// controller first chooses how many, 0 to the most that can change (rule 4-8-1).
    SetResources { rested: bool, count: u32, who: Who, up_to: bool },
    /// Play a card by effect: from a zone, or the effect's own card. Entry rules apply and, with
    /// `on_play`, its `on-play` effects fire. With `rested` the card enters tired.
    Play { src: PlaySource, cost: PlayCost, on_play: bool, rested: bool, together: bool, group_entries: bool, entry_group_start: bool },
    /// Give the chosen unit a keyword flag until the end of the turn or the battle.
    /// `also`: more flags given together with `flag` (a unit that already has every one of them is not a candidate).
    Grant { flag: usize, also: Vec<usize>, target: BonusTarget, duration: BonusDuration },
    /// Reveal (make face up for everyone) the chosen card(s) of a hidden zone until they move.
    Reveal { sel: Selector },
    /// Reveal the top `count` cards of the library (of the controller, or with `theirs` of their first opponent). With `remember`
    /// (`count` 1) the effect remembers the card ("that card").
    /// With `life` the top card of the controller's damage zone instead (count 1): turned face up until the effect is over unless it was
    /// face up already (`State::revealed_life` remembers it, so it is turned face down again only then).
    RevealTop { count: u32, remember: bool, theirs: bool, from_buffer: bool },
    /// "Choose a cost": the controller chooses a number from `min` to `max`; the effect remembers it for a later step.
    ChooseNumber { min: i64, max: i64 },
    /// "Look at N cards from the top of your (opponent's) deck" and nothing more: the controller is shown the cards, which stay where
    /// they are (rule 11-3-3).
    Peek { count: u32, theirs: bool },
    /// Move the card the effect remembers ("that card"), while it lies in the controller's library, to a zone (on top with `top`).
    /// With `library_only` only while it still lies in the controller's library ("place the rest at the bottom" after a revealed
    /// card that may have been played).
    /// With `from` (a zone that is neither the library nor a unit zone): only while the card lies in that zone of the controller
    /// ("add it to the top of your Life cards" after selecting a card of your hand or trash); `face_up` puts it face up in a damage
    /// zone.
    MoveThat { to: usize, top: bool, library_only: bool, from: Option<usize>, face_up: bool },
    /// Send `count` resource cards back to the resource deck: attached to this card, or from the pool.
    ReturnResources { count: u32, from: ReturnFrom },
    /// The player `who` names returns `count` resource cards of their field (the attach pool, tired or not, and cards attached to
    /// their units) to their resource deck, choosing each one (rule 8-3-1-6 for the same choice in a cost); as many as there are.
    /// With `down_to` the player returns cards one at a time until they have no more than that number on their field ("return DON!!
    /// cards from your field to your DON!! deck until you have the same number as your opponent"); `count` is then 0.
    /// With `active_only` only active (untired) cards of the attach pool may be chosen ("return 1 of your active DON!! cards"): the
    /// cards given to units and the tired ones stay.
    ReturnChosen { count: u32, who: Who, down_to: Option<Amount>, active_only: bool },
    /// With `scale` the amount is multiplied by the scale's count, read when the bonus is given. With `to_zero` ("set the power to
    /// 0", rule 4-12) the amount is minus the unit's value when the effect resolves, and nothing when that value is 0 or less.
    Bonus { stat: usize, amount: i64, target: BonusTarget, duration: BonusDuration, scale: Option<Scale>, to_zero: bool },
    /// "Change the attack target to the selected card": the nearest pending attack is aimed at "that card" from now on, if it is a unit
    /// of the attacked player on the field (rule 1-3-1: the card's text; it is not a block).
    RetargetThat,
    /// Look at the top `count` cards of the library; take up to `take` of them (matching `filter`, if given; one at a time;
    /// `optional`: the player may stop, also with no filter) into `to`, or with `play` play the taken card (free, tired with
    /// `rested`) once the rest is placed; the rest go to the bottom (in the order the player chooses, with `order_rest`), to
    /// the top in the chosen order, to the top or the bottom (the player's choice, then the order), or to the trash.
    /// With `reveal` the cards are shown to every player (face up) instead of looked at by the controller alone.
    /// With `face_up` (`to` a damage zone) the taken card goes on top of it face up ("add up to 1 ... to the top of your Life cards
    /// face-up": open to both players, rule 3-10-2-1).
    /// With `count_up_to` ("look at up to N cards") the player first chooses how many cards to look at, 0 to `count` (rule 4-8-1); the
    /// effect remembers the number (`number`). With `play` and `take` 2 or more the effect remembers in `number` how many cards were
    /// taken to be played (they wait below the rest and enter together once the rest is placed).
    LookTop { count: u32, filter: Option<Filter>, to: usize, order_rest: bool, take: u32, optional: bool, rest: LookRest, play: bool, rested: bool, reveal: bool, face_up: bool, top: bool, reveal_taken: bool, private_take: bool, count_up_to: bool },
    /// Search a zone of your own for a card matching the filter (you may take none), move it to `to`,
    /// then optionally shuffle the library.
    Search { filter: Filter, to: usize, shuffle: bool },
    /// Return up to `count` attached cards from a unit to its owner's pool.
    Detach { count: u32, target: DetachTarget },
    /// Move the top card of `from` to the top of the damage zone (face up if asked). With `up_to` the player first
    /// chooses how many (0 to `count`, rule 4-8-1).
    AddToDamage { from: usize, count: u32, face_up: bool, who: Who, up_to: bool },
    /// Move `count` cards of the resource deck to the attach pool, tired with `rested` (else untired). With `up_to` the
    /// player first chooses how many (0 to `count`, rule 4-8-1).
    AddResources { count: u32, rested: bool, who: Who, up_to: bool },
    /// Move the top `count` cards of the library to the trash (`up_to`: the player first chooses how many).
    /// With `amount` the count is that number read when the block starts.
    /// With `remember` (one card of your own) the trashed card is "that card" ("If the trashed card has a cost of 6 or more, ...").
    Mill { count: u32, who: Who, up_to: bool, amount: Option<Amount>, remember: bool },
    /// The effect remembers a number read from the position now ("for each of your ... Characters"), for a later `number` amount.
    SetNumber { amount: Amount },
    /// Shuffle the library of each player `who` names (a shuffled library forgets its known bottom).
    Shuffle { who: Who },
    /// The effect's controller takes another turn right after the current one ("take an extra turn after this one"): the turn
    /// passes to them again instead of to the next player (open question 84). Several extra turns are taken one after the other.
    ExtraTurn,
    /// Move `count` cards from the top (or the bottom) of the damage zone of each player `who` names to that player's zone `to`,
    /// as a move by effect (no taken-card question). With `up_to` the effect's controller first chooses how many.
    /// With `keep`, never fewer than that many cards are left ("trash cards from the top of your Life cards until you have 1").
    TakeBuffer { count: u32, bottom: bool, to: usize, who: Who, up_to: bool, keep: u32 },
    /// Cancel the nearest pending attack (and the response windows waiting on it).
    CancelAction,
    /// The rest of the effect runs only if every condition holds now ("Then, if ..., ..."); otherwise the effect ends.
    Check { conditions: Vec<Cond> },
    /// "Choose one": the controller (or, with `opponent`, their opponent) picks an option; the effect goes on at the start of
    /// that option's blocks (`modes`, indices into the effect's flattened action list).
    Choose { modes: Vec<usize>, opponent: bool },
    /// Go on at action `to` (the end of a `choose` option skips the later options). Written by the loader only.
    Jump { to: usize },
    /// "At the end of this turn, ...": the blocks after this one, up to the `Stop` just before `end`, are kept for the end of the
    /// turn (rule 6-6-1-2) and the effect goes on at `end`. Written by the loader from a `delayed` block. `at` names another time to
    /// keep them for: the end of the battle in progress (rule 7-1-5-2), or the start of the next Main Phase of a player (rule 6-5-1).
    Delayed { end: usize, at: DelayedAt },
    /// "Look at up to 1 card from the top of your (or your opponent's) Life cards and place it at the top or bottom": the controller
    /// chooses whose damage zone (or none), sees its top card, and leaves it on top or puts it at the bottom. `mine` / `theirs`: which
    /// players' zones may be chosen.
    LookBuffer { mine: bool, theirs: bool },
    /// "Look at all of your (your opponent's) Life cards; place `to_deck` of them at the top of your deck and place the rest back in
    /// any order": the controller chooses, one question at a time, the cards for the deck, then the Life cards from the top down.
    ArrangeBuffer { theirs: bool, to_deck: u32 },
    /// K.O. "that card" (the card an earlier step chose), if it is still on the field and may be K.O.'d by this effect.
    RemoveThat { require_success: bool },
    /// The end of a `delayed` block's blocks: an effect kept for the end of the turn ends here. Written by the loader only.
    Stop,
    /// "You may ...": the controller is asked yes or no (rule 8-4-4: the choice is made while the effect resolves); with no the effect
    /// goes on at `end`, after the optional blocks that follow this one. Written by the loader from a `may` block.
    /// With `opponent` the controller's (first) opponent is asked instead ("your opponent may ..."); with `conditions` yes is offered
    /// only while they hold (the optional part can be done in full). A `may` with an `else` part ("If they do not, ...") is followed by
    /// the optional blocks, a `Jump` past the `else` blocks, then the `else` blocks: `end` is where the `else` blocks start.
    May { end: usize, opponent: bool, conditions: Vec<Cond> },
    /// "... if <condition>" in the middle of an effect: the blocks that follow (up to `end`) run only when the conditions hold (read
    /// as a `check` reads them); otherwise the effect goes on at `end` (an `else` part, then the rest). Written by the loader from an
    /// `if` block.
    If { conditions: Vec<Cond>, end: usize },
    /// "Trash cards from your hand until you have N cards in your hand": each named player, in turn order, discards one card at a
    /// time (their choice) while their hand holds more than `keep`.
    DiscardTo { keep: u32, who: Who },
    /// "Draw cards so that you have N cards in your hand": each named player draws until their hand holds `keep` cards (none when it
    /// already does).
    DrawTo { keep: u32, who: Who },
    /// "You win the game": the effect's controller wins while the effect is processed, and the game ends (rule 1-2-5).
    Win,
    /// The card the effect remembers ("that card") is also remembered by the effect's own card for the rest of the turn, for its other
    /// effects ("that Character" in a later [Activate: Main]); forgotten when either card changes area (rule 3-1-6) or the turn ends.
    Remember,
    /// The effect's number becomes how many cards are given to the card the effect's own card remembered (`Remember`): 0 when it
    /// remembers none or the card is no longer on the field.
    RecallAttached,
}

/// Where the cards looked at and not taken go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookRest {
    Bottom,
    /// Back on top, in the order the player chooses.
    Top,
    /// The player chooses the top or the bottom for all of them, then their order.
    TopOrBottom,
    Trash,
}

/// Where a `play` block finds the card.
#[derive(Clone, Debug)]
pub enum PlaySource {
    /// The effect's own card (a trigger card that plays itself).
    SelfCard,
    /// The card an earlier step remembered ("you may play that card": a revealed card), while it lies in a zone of the controller
    /// that is not a unit zone.
    ThatCard,
    /// The cards earlier `select` blocks with `keep` picked (at most two), that can be played now: with two, the controller chooses the
    /// one that enters normally (`Purpose::PlayFirst`) and the other enters rested (the block's `rested`); with one it enters normally.
    Picked,
    Chosen(Selector),
}

/// What playing a card by effect costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayCost {
    Free,
    /// This amount, paid the way the ruleset's first play action pays.
    Pay(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnFrom {
    /// The cards attached to the effect's own card.
    Attached,
    /// The cards of the attach pool.
    Pool,
}

#[derive(Clone, Debug)]
pub enum DetachTarget {
    SelfCard,
    Chosen(Selector),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// A player starts it on their own turn (an action named `activate`).
    Activate,
    OnPlay,
    OnAttack,
    OnDestroyed,
    /// A card left a damage zone because its owner took damage.
    OnTaken,
    /// Played as a response in a response window (see `Effect::window`).
    OnResponse,
    /// The start of the controller's own turn / of an opponent's turn.
    StartOfTurn,
    StartOfOpponentTurn,
    /// The end of the controller's own turn / of an opponent's turn.
    EndOfTurn,
    EndOfOpponentTurn,
    /// This card was stepped in front of an attack (chosen as the new target by a redirect).
    OnBlock,
    /// A unit of the controller was attacked.
    OnAttacked,
    /// A card left a unit zone (destroyed or moved away).
    OnLeave,
    /// A card was played (see `Effect::when` for the filter on the played card).
    OnCardPlayed,
    /// An opponent declared an attack (`when` filters the attacking unit); resolves after the attacker's `on-attack`.
    OnOpponentAttack,
    /// A battle this unit took part in is over (`when` filters the unit it fought).
    OnBattleEnd,
    /// Resource cards of the controller were returned from the field to the resource deck (`min_count`: at least that many at
    /// once; `by`: whose effect returned them).
    OnResourcesReturned,
    /// A card was destroyed (K.O.'d) on the field (`when` filters the destroyed card; `by`: whose effect destroyed it).
    OnCardDestroyed,
    /// A one-shot card (a kind played to a zone that is not a unit zone, an Event) was used from the hand (`when` filters it). Its
    /// reactions wait until the card's own effect has resolved (rule 8-6-3).
    OnCardActivated,
    /// This unit became rested (it was active): by attacking, blocking, an effect or a cost.
    OnRested,
    /// This unit's attack dealt damage to a player (cards left their damage zone).
    OnHit,
    /// A replacement effect (rule 8-1-3-4): "if this card would be K.O.'d, ... instead" (by a battle or an effect).
    InsteadOfDestroy,
    /// A replacement effect: "if this card would be K.O.'d in battle, ... instead".
    InsteadOfDestroyInBattle,
    /// A replacement effect: "if this card would be removed from the field (K.O.'d, or moved away by an effect), ... instead".
    InsteadOfLeave,
    /// A card was trashed from the controller's hand by an effect or a cost (`when` filters it; `by`: whose effect).
    OnDiscarded,
    /// A card's `on-taken` effect was activated (any player's, unless `when` says whose: "When a [Trigger] activates").
    OnTriggerActivated,
    /// A card left a damage zone (damage, an effect or a cost) for another zone: "when a card is removed from your opponent's Life
    /// cards". `when` (side only) says whose damage zone; `from` (written `to` in card files) the zone the card went to.
    OnBufferLeft,
    /// This unit K.O.'d the unit it battled (rule 7-1-4-1-2): "when this Character battles and K.O.'s your opponent's Character".
    OnDestroyInBattle,
    /// A unit of the controller declared an attack (rule 7-1-1; `when` filters the attacking unit): "when your Leader attacks".
    OnOwnAttack,
    /// The controller took damage (rule 4-6-2: one event per damage dealt, however many points): "when you take damage".
    OnDamaged,
    /// A unit was given a resource card (rule 6-5-5-1: by the give action, an effect or a cost, or moved from another unit; one event
    /// per card). Without `when` the effect's own card; `when` filters the unit given the card.
    OnGiven,
    /// The controller drew a card other than by the turn's draw step or the setup ("when you draw a card outside of your Draw
    /// Phase"): one event per card.
    OnDraw,
    /// The controller's damage zone became empty (its last card left it, by damage, an effect or a cost): "when your number of Life
    /// cards becomes 0".
    OnBufferEmpty,
    /// "At the start of the game" (rule 5-2-1-5-1): a Leader's effect processed during the game's setup, once the first and second
    /// player are known (ruleset step `start-effects`).
    OnGameStart,
    /// A replacement effect: "if this card would be rested (by your opponent's Character's effect), ... instead" (rule 8-1-3-4).
    InsteadOfRest,
    /// A replacement effect: "if you would take damage, ... instead" (rule 8-1-3-4; the whole damage, however many points).
    InsteadOfDamage,
    /// The controller dealt damage to a player (rule 4-6-2: one event per damage dealt, by an attack or an effect): "when you deal
    /// damage to your opponent's Life".
    OnDamageDealt,
    OnAttackedAfterRedirect,
}

impl Trigger {
    /// For a replacement trigger: does it replace a card leaving the field this way (rule 8-1-3-4)?
    pub fn replaces(self, leaving: Leaving) -> bool {
        match self {
            Trigger::InsteadOfDestroy => matches!(leaving, Leaving::DestroyedInBattle | Leaving::DestroyedByEffect),
            Trigger::InsteadOfDestroyInBattle => leaving == Leaving::DestroyedInBattle,
            Trigger::InsteadOfLeave => matches!(leaving, Leaving::DestroyedInBattle | Leaving::DestroyedByEffect | Leaving::Move { .. }),
            Trigger::InsteadOfRest => leaving == Leaving::Rest,
            Trigger::InsteadOfDamage => matches!(leaving, Leaving::Damage { .. }),
            _ => false,
        }
    }
    pub fn is_replacement(self) -> bool {
        matches!(self, Trigger::InsteadOfDestroy | Trigger::InsteadOfDestroyInBattle | Trigger::InsteadOfLeave | Trigger::InsteadOfRest | Trigger::InsteadOfDamage)
    }
    /// A replacement of a card leaving the field (the ones a player rule `replace` may give).
    pub fn is_leaving_replacement(self) -> bool {
        matches!(self, Trigger::InsteadOfDestroy | Trigger::InsteadOfDestroyInBattle | Trigger::InsteadOfLeave)
    }
}

/// How a card would leave the field, for replacement effects (rule 8-1-3-4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// K.O.'d in battle (rule 7-1-4-1-2).
    DestroyedInBattle,
    /// K.O.'d by an effect.
    DestroyedByEffect,
    /// Moved away by an effect to the zone `to` (on top with `top`).
    Move { to: usize, top: bool, face_up: bool, private: bool, reveal: bool },
    /// Would be rested by an effect (the replaceable event of `instead-of-rest`; the card stays active when it is replaced).
    Rest,
    /// A player would take `n` points of damage (`instead-of-damage`): `banish` as for the damage, `dealer` the player dealing it,
    /// `hit_by` the attacking unit when it is an attack's damage (its `on-hit` effects follow once the damage is really dealt). The
    /// card named by the waiting task is the damaged player's Leader.
    Damage { n: u32, discard_damage_cards: bool, dealer: usize, hit_by: Option<crate::state::Handle> },
}

/// Whose effect caused the event an effect reacts to (`Effect::by`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByWho {
    /// An effect (or a cost) of the reacting effect's controller.
    SelfPlayer,
    /// An effect (or a cost) of an opponent.
    Opponent,
    /// Any effect or cost (not a battle or a rule).
    AnyEffect,
}

#[derive(Clone, Debug)]
pub enum Cost {
    Counter { counter: usize, amount: i64 },
    /// Tire this many untired cards in a zone.
    Rest { zone: usize, amount: i64 },
    /// Discard `count` cards of your hand that match the filter (the player chooses which).
    Discard { filter: Filter, count: u32 },
    /// Tire the effect's own card.
    RestSelf,
    /// Return this many of the cards attached to the effect's own card to the resource deck.
    ReturnAttached { amount: i64 },
    /// Return this many resource cards from anywhere on your side (tired pool cards first, then ready ones, then
    /// attached ones, latest first) to the resource deck.
    ReturnResources { amount: i64 },
    /// Move the effect's own card, if it lies in a unit zone other than the leader zone, to a zone (the trash, the hand,
    /// the library; on top with `top`). As a move by effect: temporary effects end, attached cards return, `on-leave` fires.
    /// With `test` the card must match it as it is now ("trash this Character with a cost of 20 or more").
    MoveSelf { to: usize, top: bool, test: Option<Filter> },
    /// Choose exactly `count` of your own cards matching the block's selector and apply the block to each (one question per
    /// card): `remove` (destroy), `move` (to a zone), `rest`, `reveal` or `bonus`. With `order` (a `move` to the end of the
    /// library) the owner then orders the moved cards, one question at a time.
    Choose { block: Box<Block>, count: u32, order: bool },
    /// Move `count` cards from the damage zone (top, bottom, or the player's choice of top or bottom) to a zone.
    BufferCards { count: u32, from: BufferEnd, to: usize },
    /// Move every card of the damage zone to a zone ("add all of your Life cards to your hand"): the cost is paid with no card when
    /// the zone is empty (open question 80).
    AllBufferCards { to: usize, nonempty: bool },
    /// Move the top `count` cards of the library to the trash.
    Mill { count: u32 },
    /// Return this many untired resource cards of the attach pool to the resource deck.
    ReturnActiveResources { amount: i64 },
    /// Turn `count` cards at an end of the damage zone (the top, the bottom, or the player's choice of the top or the bottom card)
    /// face up (`up`) or face down; each must be in the other state (rule 1-3-2-1), and with a choice only such an end is offered.
    TurnBuffer { count: u32, up: bool, from: BufferEnd },
    /// Return `count` resource cards of your field (the attach pool, tired or not, and cards attached to your units) to the resource
    /// deck, choosing each one (rule 8-3-1-6); with `or_more`, then as many more as you choose (rule 8-3-1-6, "X or more").
    ReturnChosen { count: u32, or_more: bool },
    /// Return `count` resource cards attached to your units to the attach pool, rested ("return 2 total of your currently given DON!!
    /// cards to your cost area rested"), choosing each one (question `move-given`).
    DetachChosen { count: u32 },
    /// Several costs, all paid.
    Multi(Vec<Cost>),
    /// "Trash X or Y": the player pays exactly one of these parts, choosing among those that can be paid (question `cost-alternative`,
    /// asked even when one can; rule 8-3-1). The choice is kept in the bits from `ALT_SHIFT` of the task's progress.
    Either(Vec<Cost>),
}

/// The bit of an ordered move's progress that says its second pick (`also`) is under way.
pub const ALSO_PHASE: u32 = 1 << 27;

/// Where a cost with alternatives keeps the chosen one (plus 1) in a task's progress (`sub`); the bits below are that part's progress.
pub const ALT_SHIFT: u32 = 24;

/// Which end of the damage zone a cost takes cards from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferEnd {
    Top,
    Bottom,
    /// The player chooses the top or the bottom card (a question, unless the zone holds one card).
    Either,
}

impl Cost {
    /// The discard part of the cost, if any.
    pub fn discard_part(&self) -> Option<(&Filter, u32)> {
        match self {
            Cost::Discard { filter, count } => Some((filter, *count)),
            Cost::Multi(v) => v.iter().find_map(|c| c.discard_part()),
            _ => None,
        }
    }
    /// Does this part ask the player something while it is paid (which cards, or which end)?
    pub fn asks(&self) -> bool {
        matches!(self, Cost::Discard { .. } | Cost::Choose { .. } | Cost::BufferCards { from: BufferEnd::Either, .. } | Cost::TurnBuffer { from: BufferEnd::Either, .. } | Cost::ReturnChosen { .. } | Cost::Either(_) | Cost::DetachChosen { .. })
    }
    /// The part being paid and its own progress: for alternatives, the chosen one (if any) and the low bits of `sub`.
    pub fn active(&self, sub: u32) -> (&Cost, u32) {
        match self {
            Cost::Either(alts) => match (sub >> ALT_SHIFT).checked_sub(1).and_then(|k| alts.get(k as usize)) {
                Some(a) => (a, sub & ((1 << ALT_SHIFT) - 1)),
                None => (self, sub),
            },
            _ => (self, sub),
        }
    }
    /// The cards of the effect's own card that join an ordered move at the end of the library: 1 when the whole cost puts the effect's own
    /// card at the end of the library `lib` ("place this Character and 1 [X] from your trash at the bottom of your deck in any order"),
    /// so the owner orders it together with the cards the ordered part moved.
    pub fn order_extra(&self, lib: usize) -> u32 {
        match self {
            Cost::MoveSelf { to, top: false, .. } => (*to == lib) as u32,
            Cost::Multi(v) => v.iter().map(|c| c.order_extra(lib)).sum::<u32>().min(1),
            _ => 0,
        }
    }
    /// Does the cost move the effect's own card away?
    pub fn has_move_self(&self) -> bool {
        match self {
            Cost::MoveSelf { .. } => true,
            Cost::Multi(v) => v.iter().any(|c| c.has_move_self()),
            _ => false,
        }
    }
    /// The parts paid with questions, in the order they are paid (after every part that needs none).
    pub fn question_parts(&self) -> Vec<&Cost> {
        match self {
            Cost::Multi(v) => v.iter().filter(|c| c.asks()).collect(),
            c if c.asks() => vec![c],
            _ => Vec::new(),
        }
    }
}

impl Trigger {
    /// One bit per trigger, for `Game::trigger_mask`.
    pub fn bit(self) -> u64 {
        1 << (self as u64)
    }
    /// The trigger's name as card files spell it.
    pub fn name(self) -> &'static str {
        match self {
            Trigger::Activate => "activate",
            Trigger::OnPlay => "on-play",
            Trigger::OnAttack => "on-attack",
            Trigger::OnDestroyed => "on-destroyed",
            Trigger::OnTaken => "on-taken",
            Trigger::OnResponse => "on-response",
            Trigger::StartOfTurn => "start-of-turn",
            Trigger::StartOfOpponentTurn => "start-of-opponent-turn",
            Trigger::EndOfTurn => "end-of-turn",
            Trigger::EndOfOpponentTurn => "end-of-opponent-turn",
            Trigger::OnBlock => "on-block",
            Trigger::OnAttacked => "on-attacked",
            Trigger::OnLeave => "on-leave",
            Trigger::OnCardPlayed => "on-card-played",
            Trigger::OnOpponentAttack => "on-opponent-attack",
            Trigger::OnBattleEnd => "on-battle-end",
            Trigger::OnResourcesReturned => "on-resources-returned",
            Trigger::OnCardDestroyed => "on-card-destroyed",
            Trigger::OnCardActivated => "on-card-activated",
            Trigger::OnRested => "on-rested",
            Trigger::OnHit => "on-hit",
            Trigger::InsteadOfDestroy => "instead-of-destroy",
            Trigger::InsteadOfDestroyInBattle => "instead-of-destroy-in-battle",
            Trigger::InsteadOfLeave => "instead-of-leave",
            Trigger::OnDiscarded => "on-discarded",
            Trigger::OnTriggerActivated => "on-trigger-activated",
            Trigger::OnBufferLeft => "on-buffer-left",
            Trigger::OnDestroyInBattle => "on-destroy-in-battle",
            Trigger::OnOwnAttack => "on-own-attack",
            Trigger::OnDamaged => "on-damaged",
            Trigger::OnGiven => "on-given",
            Trigger::OnDraw => "on-draw",
            Trigger::OnBufferEmpty => "on-buffer-empty",
            Trigger::OnGameStart => "start-of-game",
            Trigger::InsteadOfRest => "instead-of-rest",
            Trigger::InsteadOfDamage => "instead-of-damage",
            Trigger::OnDamageDealt => "on-damage-dealt",
            Trigger::OnAttackedAfterRedirect => "on-attacked-after-redirect",
        }
    }
}

/// How often an ability may be used in one turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnceScope {
    /// Once per card instance.
    Card,
    /// Once per card name, shared by every card with that name.
    Name,
}

#[derive(Clone, Debug)]
pub struct Effect {
    pub trigger: Trigger,
    pub invoked_timing: Option<Trigger>,
    /// For `on-response` effects: the response window (index into `Ruleset::windows`).
    pub window: Option<usize>,
    pub conditions: Vec<Cond>,
    pub cost: Option<Cost>,
    /// Ask the controller whether to run the effect (even with no cost).
    pub optional: bool,
    pub once: Option<OnceScope>,
    /// The effect (an index into the card's effects) whose once-per-turn limit this one uses: its own index, or the first effect of
    /// the card with the same `once_group` ("[Once Per Turn] This effect can be activated when A or when B": two events, one limit).
    pub once_slot: usize,
    /// A filter on the subject card of the event (the played card of `on-card-played`, the card that left
    /// for `on-leave`, the attacked unit for `on-attacked`); side is relative to the effect's controller.
    pub when: Option<Filter>,
    /// The event must have been caused by this player's effect (event triggers and `on-destroyed`, `on-leave`).
    pub by: Option<ByWho>,
    /// The card whose effect (or cost) caused the event must match these tests of printed data (side relative to the effect's
    /// controller): "by your {X} type card's effect", "by your opponent's Character's effect".
    pub by_card: Option<Filter>,
    pub exclude_taken_cause: bool,
    /// A replacement effect that applies without asking ("... instead" with no "you may", open question 66; also "cannot be K.O.'d"
    /// that is used up): whenever it is listed and can be carried out it is applied (rule 8-1-3-4-5), the player is not asked.
    pub required: bool,
    /// A replacement effect of a second event ("would be K.O.'d or would be removed from the field by your opponent's effect"): the
    /// trigger and `by` of the other event. Either event lets the one effect apply, with one question and one limit.
    pub or_event: Option<(Trigger, Option<ByWho>)>,
    /// `on-resources-returned`: at least this many cards at once (default 1).
    pub min_count: u32,
    /// `on-card-played`: only a card played from this zone ("played from your trash"). `on-life-left`: only a card that went to this
    /// zone ("added to your hand from your Life").
    pub from: Option<usize>,
    pub actions: Vec<Block>,
    /// The card picked, trashed or revealed while paying the cost becomes "that card" ("the trashed card", "the revealed card").
    pub remember_cost: bool,
}

impl Effect {
    /// A replacement effect in the short form (rule 8-1-3-4): the card's own, "you may trash 1 card from your hand instead", asked by
    /// offering the hand cards. Every other replacement effect is asked yes or no and its cost and actions are the replacing action.
    pub fn replace_short(&self) -> bool {
        self.trigger.is_replacement() && !self.required && self.or_event.is_none() && self.cost.is_none() && self.when.is_none() && self.by.is_none() && matches!(self.actions.as_slice(), [Block::Discard { count: 1, who: Who::SelfPlayer, random: false, amount: None }])
    }
}

/// Who a continuous effect applies to.
#[derive(Clone, Debug)]
pub enum ContTarget {
    SelfCard,
    /// Units matching the filter, side relative to the source's controller; the zone is the board or the leader zone.
    Others(Filter),
}

/// An effect that holds while its source card is on the board or in the leader zone and its
/// conditions hold. Evaluated from the state whenever a value is read; nothing is stored.
#[derive(Clone, Debug)]
pub struct Continuous {
    pub conditions: Vec<Cond>,
    /// Read conditions after applying the continuous effects of the first layer.
    pub after_continuous: bool,
    pub to: ContTarget,
    pub stat: Option<(usize, i64)>,
    pub flag: Option<usize>,
    /// The effect holds while its card is in its owner's hand (and only then), and changes that card itself.
    pub in_hand: bool,
    /// The stat amount is multiplied by this count (read from the position whenever the value is read).
    pub scale: Option<Scale>,
    /// A protection flag that holds only against some cards: the opposing card in battle (`cannot-be-destroyed-in-battle`), or the
    /// card whose effect would K.O. it (`cannot-be-destroyed-by-effects`), must match this filter (side relative to the protected
    /// card's owner). Such a flag is not one the card simply has (`has_flag` leaves it out).
    pub vs: Option<Filter>,
    /// The base value of a stat of the cards reached becomes this (rules 4-9-2, 4-9-2-1: with several effects setting it, the
    /// highest applies, one-shot ones included). Read like the other continuous values; filters on base values read it outside the
    /// working out of continuous effects.
    pub set_base: Option<(usize, BaseValue)>,
    /// A limit on what the units reached may attack (rule 1-3-1: the card's text), as `(only, filter)`: with `only` they may attack
    /// only cards matching the filter ("your opponent cannot attack any card other than the Character [X]"), otherwise no card
    /// matching it ("this Character cannot attack a Leader on the turn in which it is played"). Sides relative to the controller.
    pub attack: Option<(bool, Filter)>,
    pub attack_alternative: Option<(String, u8)>,
    /// Cards of the controller matching this filter (printed data) that are played enter the field rested ("Your Character cards are
    /// played rested"; the rule of the play, so only a card played, by the action or an effect, not one moved onto the field).
    pub play_rested: Option<Filter>,
    /// The effect negates other effects (rule 8-2): all the effects of the units reached (`to`), or the effects of the controller's
    /// cards that have one of some triggers. The cards that negate are looked at as they are printed and given statuses go: a card
    /// is never switched off by another card's continuous negation (open question 89), so nothing depends on itself.
    pub negate: Option<Negate>,
    /// While it holds, one of the resource cards the controller places from their resource deck during their own phase (the DON!!
    /// Phase) is given to the card itself instead of lying in the cost area ("1 DON!! card placed during your DON!! Phase is given to
    /// your Leader", rules 6-4-1, 6-5-5-1). Whether it holds is read just before each card is placed; at most one card per phase.
    pub place_given: bool,
}

/// What a continuous negation negates (`Continuous::negate`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Negate {
    /// Every effect of the units the continuous effect reaches (rule 8-2-1-1: nothing activates, no choice is made, no cost is paid;
    /// printed keywords are effects, open question 58).
    All,
    /// The effects of the controller's cards with one of these triggers do not activate ("Your [On Play] effects are negated").
    Triggers(Vec<Trigger>),
}

/// The value a continuous `set_base` gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseValue {
    Value(i64),
    /// The base value of the same stat on the controller's leader (its printed value or one an effect of the turn set; never a value a
    /// continuous effect sets, so nothing depends on itself).
    OwnPrimaryUnit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    pub ruleset_version: String,
    pub date: String,
    pub tests: Vec<String>,
}

/// What a card's own "under the rules of this game" text changes when it is a deck's leader (rules 5-1-2, 1-2-1-1-2, 1-3-1).
#[derive(Clone, Debug, Default)]
pub struct CardRules {
    /// Every card of the deck that starts in the library must match this (printed data).
    pub deck_only: Option<Filter>,
    /// No card of the deck that starts in the library may match any of these.
    pub deck_not: Vec<Filter>,
    /// Exact numbers of cards of some kinds in the deck, replacing the ruleset's limits for those kinds ("your DON!! deck consists of
    /// 6 cards").
    pub kind_counts: Vec<(usize, u32)>,
    /// "Your face-up Life cards are placed at the bottom of your deck instead of being added to your hand, according to the rules"
    /// (rules 7-1-4-1-1-2, 4-6-2; open question 98): a face-up Life card taken as damage goes face down to the bottom of its owner's
    /// library instead of to the hand. Its [Trigger] may still be used (provisional reading).
    pub face_up_buffer: FaceUpBufferRule,
    pub mirror_uses_turn_order: bool,
    /// What running out of library cards does to the player while this card is their leader.
    pub deck_out: DeckOutChange,
}

impl CardRules {
    pub fn is_empty(&self) -> bool {
        self.deck_only.is_none() && self.deck_not.is_empty() && self.kind_counts.is_empty() && self.face_up_buffer == FaceUpBufferRule::Default && !self.mirror_uses_turn_order && self.deck_out == DeckOutChange::Lose
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FaceUpBufferRule {
    #[default]
    Default,
    DamageToLibrary,
    ReplaceHandWithLibrary,
}

/// A leader's change to the deck-out loss (rule 1-2-1-1-2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeckOutChange {
    /// As the ruleset says.
    #[default]
    Lose,
    /// "When your deck is reduced to 0, you win the game instead of losing."
    Win,
    /// An empty deck does not lose at once; the loss comes at the end of the turn in which the deck ran out.
    EndOfTurn,
}

#[derive(Clone, Debug)]
pub struct CardDef {
    /// The effective block for this card number, shared by all printings.
    pub block: Option<String>,
    /// Officially shown but not yet released (card status `preview`): legal only in a format that allows previews.
    pub preview: bool,
    pub id: String,
    pub name: String,
    pub kind: usize,
    /// Stat values, indexed like `Ruleset::stats` (missing stats are 0).
    pub stats: Vec<i64>,
    pub colors: Vec<String>,
    pub traits: Vec<String>,
    pub rarity: Option<String>,
    /// A free-form attribute word (for example a damage type): the first of `attributes`.
    pub attribute: Option<String>,
    /// Every attribute word the card has (a card may have several; filters test any / all of them).
    pub attributes: Vec<String>,
    pub effects: Vec<Effect>,
    pub continuous: Vec<Continuous>,
    /// Keyword flags (indices into `Ruleset::flags`).
    pub flags: Vec<usize>,
    /// Names the card is also treated as having (in every zone): name filters test them too.
    pub alt_names: Vec<String>,
    /// The card's own text lifts the copy limit: a deck may hold any number of it (rules 5-1-2-3, 5-1-2-4, 1-3-1).
    pub any_copies: bool,
    /// The card's own changes to the rules of the game, as a deck's leader.
    pub rules: CardRules,
    pub text: String,
    pub verified: Option<Verified>,
    /// Names of building blocks / conditions the engine does not have. Non-empty means
    /// the card is `needs-block` and cannot be played.
    pub needs: Vec<String>,
    /// A resource variant only: the stat bonus this card gives when attached, instead of the attach action's `bonus`.
    pub attach_bonus: Option<i64>,
    /// A resource variant only: while the card is in the resource deck it is always the next card taken from it.
    pub resource_first: bool,
    /// A resource variant only: the id of the format that puts it into decks. Deck lists never name such a card.
    pub supplied_by: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Deck {
    pub id: String,
    pub name: String,
    /// Card indices, one entry per copy, in file order.
    pub cards: Vec<usize>,
    /// The format the deck was checked against, if it names one.
    pub format: Option<String>,
}

/// A format file: a dated list of banned (and restricted) cards, kept apart from the ruleset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatDef {
    /// Preview cards may be in decks (the Preview format only; never an official format).
    pub allow_preview: bool,
    pub name: Option<String>,
    pub legal_blocks: Option<std::collections::BTreeSet<String>>,
    pub rotated_on: BTreeMap<String, String>,
    pub effective_on: Option<String>,
    pub id: String,
    pub version: String,
    pub banned: Vec<String>,
    pub banned_pairs: Vec<[String; 2]>,
    /// Card id and the most copies allowed.
    pub restricted: Vec<(String, u32)>,
    /// The version of the published rules document this format follows, if the file says.
    pub rules_version: Option<String>,
    /// SHA-256 (hex) of that rules document, if the file says.
    pub rules_sha256: Option<String>,
    /// An opt-in test format (an event variant still being checked): never a default, never ranked.
    pub beta: bool,
    /// Short notes for players about the format (for example readings still to be confirmed).
    pub notes: Vec<String>,
    /// Resource cards the format swaps into every deck (for example one stronger resource card in place of a plain one).
    pub resource_variants: Vec<ResourceVariant>,
}

/// A format's resource variant: `copies` of the deck's plain resource cards of `kind` become this card in every deck played in
/// the format. The variant is a card of its own (`card`, an index into `Game::cards`), so it is told apart wherever it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceVariant {
    pub card: usize,
    pub kind: usize,
    pub copies: u32,
}

impl FormatDef {
    /// Use the same explanation in deck validation and in the editor.
    /// Preview cards are checked first: they are legal only where the format allows previews.
    pub fn block_error(&self, card: &CardDef) -> Option<String> {
        let name = self.name.as_deref().unwrap_or(&self.id);
        if card.preview && !self.allow_preview {
            return Some(format!("{} is a preview card. It is not released yet, so it is not legal in {name}. Use the Preview format.", card.id));
        }
        let legal = self.legal_blocks.as_ref()?;
        let Some(block) = &card.block else {
            return Some(format!("{} has no block information for {name}.", card.id));
        };
        if legal.contains(block) {
            return None;
        }
        Some(match self.rotated_on.get(block) {
            Some(date) => format!("{} rotated out of {name} on {date} (block {block}).", card.id),
            None => format!("{} is in block {block}, which is outside {name}.", card.id),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub online_rooms: bool,
    pub life_tiebreaks: bool,
    pub game: String,
    pub format: u32,
    pub pack_id: String,
    pub pack_version: String,
    pub ruleset_version: String,
    pub rules_source: String,
    pub license: String,
    pub art: String,
    /// The display name of the game (optional).
    pub title: Option<String>,
    /// The game maker asks the platform to label this game as unofficial.
    pub unofficial: bool,
}

/// A loaded, validated pack: ruleset plus cards plus decks.
#[derive(Clone, Debug)]
pub struct Game {
    pub manifest: Manifest,
    /// The rules family the pack plays by, if its ruleset names one (then `ruleset` is only a placeholder
    /// and the family owns the rules; see `crate::family`).
    pub family: Option<crate::family::FamilySetup>,
    pub ruleset: Ruleset,
    /// Shared between games loaded together (`Loader`) and with the games made from this one (`with_decks`).
    pub cards: Arc<Vec<Arc<CardDef>>>,
    pub card_index: Arc<BTreeMap<String, usize>>,
    /// For each card, the index of the first card with the same name (cards that share a name share once-per-name limits).
    pub name_groups: Arc<Vec<usize>>,
    pub(crate) source: Arc<crate::pack::Source>,
    pub decks: Vec<Deck>,
    /// Format files (`formats/<id>.json`).
    pub formats: Vec<FormatDef>,
    /// Does any card have a continuous effect? (Lets the engine skip scanning for them when none can exist.)
    pub any_continuous: bool,
    /// Does any card have a continuous effect that grants a keyword flag?
    pub any_continuous_flag: bool,
    /// Some card has a continuous attack limit (`attack_only` / `attack_not`).
    pub any_attack_limit: bool,
    /// Does any card have a continuous effect that makes some cards enter played rested?
    pub any_play_rested: bool,
    /// Some condition reads what happened earlier in the turn (`Cond::ThisTurn`): only then do players keep a record of the turn.
    pub any_turn_log: bool,
    /// Does any card have a continuous effect that sets a base value (`Continuous::set_base`)?
    pub any_set_base: bool,
    /// Does any card have a continuous effect that works from the hand (`Continuous::in_hand`)?
    pub any_hand_continuous: bool,
    /// Does the ruleset declare a flag meaning `effects-negated` (so negation must be looked for)?
    pub any_negate: bool,
    /// Some flag of the ruleset has meaning `attack-cost-discard` (attacks may cost hand cards).
    pub any_attack_cost: bool,
    /// Does any card negate by a continuous effect or a player rule (`Continuous::negate`, `PlayerRule::NegateTriggers`)?
    pub any_negate_rule: bool,
    /// Which triggers any card has an effect for (`Trigger::bit` of each), so events nobody reacts to cost nothing.
    pub trigger_mask: u64,
    /// FNV-1a 64-bit hash of the pack's data files (not cryptographic; a sanity check).
    pub pack_hash: String,
    /// The board layout (`ruleset/layout.json`), if the pack has one. Display data only; the rules never read it.
    pub layout: Option<crate::layout::Layout>,
    /// The card-face hints (`ruleset/card_face.json`), if the pack has them. Display data only; the rules never read it.
    pub card_face: Option<crate::card_face::CardFace>,
    /// Where the player may fetch card images from (`ruleset/art_source.json`), if the pack names a source. Not part of the pack hash; the rules never read it.
    pub art_source: Option<crate::art_source::ArtSource>,
}

impl CardDef {
    /// The card has no text: no effect, continuous effect, keyword flag or extra name (a card with only a needs-block effect
    /// still has text).
    pub fn has_no_text(&self) -> bool {
        self.effects.is_empty() && self.continuous.is_empty() && self.flags.is_empty() && self.alt_names.is_empty() && !self.any_copies
    }
    /// True if the card has an `on-response` effect and its other effects (if any) are all `on-taken` ones (which
    /// only run from a damage zone): such a card cannot be played as an ordinary action, only in a response window.
    pub fn is_response_only(&self) -> bool {
        self.effects.iter().any(|e| e.trigger == Trigger::OnResponse)
            && self.effects.iter().all(|e| matches!(e.trigger, Trigger::OnResponse | Trigger::OnTaken))
    }
}

impl Game {
    /// Only a two-seat game with player damage zones can use the Life tiebreak sequence.
    pub fn uses_life_tiebreaks(&self) -> bool {
        self.manifest.life_tiebreaks && self.ruleset.players == 2
            && self.family.is_none() && self.ruleset.damage_zone.is_some()
    }

    /// The room protocol currently has exactly two seats.
    pub fn supports_online_rooms(&self) -> bool {
        self.manifest.online_rooms && self.ruleset.players == 2
    }

    /// The name of the rules family the pack plays by (`knock-rummy`), or `None` for an ordinary pack.
    pub fn family_name(&self) -> Option<&'static str> {
        self.family.as_ref().map(|f| f.name())
    }
    pub fn card(&self, id: &str) -> Option<&CardDef> {
        self.card_index.get(id).map(|&i| &*self.cards[i])
    }
    pub(crate) fn deck_formats(&self, decks: &[String]) -> Vec<Option<String>> {
        decks.iter().map(|id| self.deck_index(id).and_then(|i| self.decks[i].format.clone())).collect()
    }

    pub fn deck_index(&self, id: &str) -> Option<usize> {
        self.decks.iter().position(|d| d.id == id)
    }
}

impl Block {
    /// Does the block act on the effect's own card ("this Character")? An effect kept for later that does is forgotten when the
    /// card changes zones (rule 3-1-6: it is then a new card).
    pub fn refers_to_source(&self) -> bool {
        matches!(
            self,
            Block::MoveSelf { .. }
                | Block::SetRestSelf { .. }
                | Block::Bonus { target: BonusTarget::SelfCard, .. }
                | Block::Grant { target: BonusTarget::SelfCard, .. }
                | Block::SetBase { target: BonusTarget::SelfCard, .. }
                | Block::Play { src: PlaySource::SelfCard, .. }
                | Block::Detach { target: DetachTarget::SelfCard, .. }
        )
    }
    /// Does the block act on "that card" (the card an earlier step chose)?
    pub fn refers_to_that_card(&self) -> bool {
        match self {
            Block::MoveThat { .. } | Block::RemoveThat { .. } => true,
            Block::Bonus { target: BonusTarget::ThatCard, .. } | Block::Grant { target: BonusTarget::ThatCard, .. } | Block::SetBase { target: BonusTarget::ThatCard, .. } => true,
            Block::SetBase { copy: Some(CopyFrom::ThatCard), .. } => true,
            Block::Play { src: PlaySource::ThatCard, .. } => true,
            Block::Check { conditions } | Block::If { conditions, .. } => conditions.iter().any(Cond::uses_chosen_card),
            _ => false,
        }
    }
    /// The selector of a block that picks cards (one, several, all or a random one): the part the effect
    /// queue, the save loader and the sampler all treat alike.
    /// The selector picking now, given the progress `sub` (the second pick of an ordered move with `also`).
    pub fn active_selector(&self, sub: u32) -> Option<&Selector> {
        match self {
            Block::Move { also: Some(a), order: true, .. } if sub & ALSO_PHASE != 0 => Some(a),
            _ => self.selector(),
        }
    }
    pub fn selector(&self) -> Option<&Selector> {
        match self {
            Block::Remove { sel } | Block::Move { sel, .. } | Block::SetRest { sel, .. } | Block::Reveal { sel } | Block::Give { sel, .. } | Block::TurnFace { sel, .. } => Some(sel),
            Block::Bonus { target: BonusTarget::Chosen(sel), .. } | Block::Grant { target: BonusTarget::Chosen(sel), .. } => Some(sel),
            Block::SetBase { target: BonusTarget::Chosen(sel), .. } => Some(sel),
            Block::Select { sel, .. } | Block::Invoke { main: Some(sel) } => Some(sel),
            Block::Detach { target: DetachTarget::Chosen(sel), .. } => Some(sel),
            Block::Play { src: PlaySource::Chosen(sel), .. } => Some(sel),
            _ => None,
        }
    }
}
