//! The data the interface receives. Everything here is either public pack data (the card
//! catalog, rule names) or comes from one seat's `Observation`. Field names are snake_case,
//! like the engine's own wire types. 64-bit seeds travel as strings (JavaScript numbers
//! cannot hold them exactly).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tcggym_engine::{Observation, SupportStatus};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PackSource {
    /// The verified game included with this build.
    Onepiece,
    /// Classic two-player Gin Rummy, bundled inside the app.
    GinRummy,
    /// A pack folder on the user's disk.
    Folder { path: String },
    /// A private pack the app found in one of its private pack folders (see `App::list_private_packs`); the interface
    /// names only the folder's name, never a path.
    Private { name: String },
}

/// A private pack folder the app found: shown in the interface only when it exists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PrivatePackListing {
    /// Saves and replays use the manifest ID, which can differ from the folder name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
    /// The folder's name inside the private pack folder.
    pub name: String,
    /// The game id from the pack's manifest (for example `onepiece`).
    pub game: String,
    /// The display name from the manifest, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ZoneInfo {
    pub name: String,
    /// `owner`, `public` or `hidden`.
    pub visibility: String,
    pub capacity: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CounterInfo {
    pub name: String,
    pub initial: i64,
    pub max: Option<i64>,
}

/// Names of the zones that play the standard parts (see the pack format's `roles`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RolesInfo {
    pub library: String,
    pub hand: String,
    pub trash: String,
    pub board: String,
    /// The zone that holds each player's leader unit, if the ruleset has leaders.
    pub primary_unit: Option<String>,
    /// The resource deck zone, if the ruleset has one.
    pub resource_deck: Option<String>,
    /// The stage zone (a second play zone whose card is a unit that never attacks), if the ruleset has one.
    pub support_zone: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindInfo {
    pub name: String,
    pub play_to: String,
}

/// The attach action of a ruleset: cards from `pool` are attached to units for `bonus` of `stat`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AttachInfo {
    pub pool: String,
    pub stat: String,
    pub bonus: i64,
    pub max_per_unit: u32,
    /// The bonus counts only during the owner's turn.
    pub owner_turn_only: bool,
}

/// The cost of an effect: `amount` of the counter `counter`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CostInfo {
    /// A counter name (`kind` `counter`) or a zone whose cards are tired (`kind` `rest`).
    pub counter: String,
    pub amount: i64,
    /// `counter`, `rest`, `discard`, `tire-self`, `return` or `multi:a+b`.
    pub kind: String,
    /// For a discard cost: the cards that may be discarded, in words (empty when any card will do).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// For several costs: every part, in order (empty for a single cost).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<CostInfo>,
}

/// What the interface may say about one effect of a card (same order as in the card file).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EffectInfo {
    /// One Piece action cues indexed by the public pending action. Empty entries are bookkeeping.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    /// `on-play`, `on-attack`, `on-destroyed`, `on-taken` or `on-response`.
    pub trigger: String,
    pub optional: bool,
    pub cost: Option<CostInfo>,
    /// `card` or `name` for an ability limited to once per turn.
    pub once: Option<String>,
    /// For event triggers with a `when` filter (the subject card the effect reacts to): `self`, `opponent` or `any`
    /// (whose cards), and the filter in words. Both absent when the effect reacts to its own card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_side: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

/// A response window's block and counter options, for the question texts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WindowInfo {
    pub name: String,
    /// `Some((rest, limit))` if the window lets the responder step a unit in front of the attack:
    /// whether that unit becomes tired, and how many times per attack.
    pub redirect: Option<RedirectInfo>,
    pub counter: bool,
    /// Who is asked: `actor` (the player who took the action), `defender` or `opponents`.
    pub responders: String,
    /// The window is skipped when the attacker cannot be blocked.
    pub skipped_by_unblockable: bool,
    /// Nested in another window (it opens when a response card is played there).
    pub nested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FlagInfo {
    pub name: String,
    /// `haste`, `unblockable`, `double-hit` or `banish`.
    pub meaning: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RedirectInfo {
    /// The unit that steps in front becomes tired.
    pub rest: bool,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormatInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Preview cards are allowed (the Preview format of the beta rules).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_preview: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub block_errors: BTreeMap<String, String>,
    pub effective_on: Option<String>,
    pub restricted: Vec<(String, u32)>,
    pub rules_version: Option<String>,
    pub id: String,
    pub version: String,
    pub banned: Vec<String>,
    pub banned_pairs: Vec<[String; 2]>,
    /// An opt-in test format: never a default, never ranked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub beta: bool,
    /// Short notes for players (for example readings still to be confirmed).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Resource cards the format swaps into every deck: (variant card id, copies, kind).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub resource_variants: Vec<ResourceVariantInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResourceVariantInfo {
    pub card: String,
    pub kind: String,
    pub copies: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DeckInfo {
    pub id: String,
    pub name: String,
    pub size: usize,
    /// Card id and number of copies (deck lists are public).
    pub cards: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SupportInfo {
    /// `verified`, `needs-block` or `not-started`.
    pub status: String,
    pub missing: Vec<String>,
    pub reopened: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CardInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub stats: BTreeMap<String, i64>,
    pub text: String,
    pub colors: Vec<String>,
    pub traits: Vec<String>,
    pub rarity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<String>,
    /// The card's free-form attribute word, if any.
    pub attribute: Option<String>,
    /// Only playable inside a response window.
    pub response_only: bool,
    pub support: SupportInfo,
    pub effects: Vec<EffectInfo>,
    /// The card's keyword flags.
    pub flags: Vec<String>,
    /// How many continuous effects the card has.
    pub continuous: usize,
    /// Officially revealed but not yet released (beta rules only): legal only in the Preview format.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    /// A format's resource variant only: the bonus it gives when attached (instead of the attach action's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attach_bonus: Option<i64>,
    /// A format's resource variant only: the format that adds it to decks. Deck lists never name it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supplied_by: Option<String>,
    /// A format's resource variant only: always the next card taken from the resource deck.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resource_first: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PackInfo {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unofficial: bool,
    pub online_rooms: bool,
    pub supports_rewind: bool,
    pub life_tiebreaks: bool,
    pub pack_id: String,
    pub pack_version: String,
    pub game: String,
    /// The display name from the pack's manifest, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub ruleset_id: String,
    pub ruleset_version: String,
    pub rules_source: String,
    pub license: String,
    /// `own-faces`, `local-folder` or `player-source`.
    pub art: String,
    pub bundled: bool,
    /// The built-in rules family the game is played by (`knock-rummy`), if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub players: usize,
    pub stats: Vec<String>,
    pub zones: Vec<ZoneInfo>,
    pub counters: Vec<CounterInfo>,
    pub roles: RolesInfo,
    pub kinds: Vec<KindInfo>,
    pub phases: Vec<String>,
    pub deck_min: u32,
    pub deck_max: u32,
    pub max_copies: u32,
    pub turn_limit: u32,
    /// The zone whose cards are lost when a player takes damage (life as cards), if any.
    pub damage_zone: Option<String>,
    /// The attach action (attached resources), if the ruleset has one.
    pub attach: Option<AttachInfo>,
    /// The response windows of the ruleset (same order as in the ruleset file).
    pub windows: Vec<WindowInfo>,
    /// The keyword flags of the ruleset.
    pub flags: Vec<FlagInfo>,
    /// Deck lists are secret: an observation names only the viewer's own deck.
    pub secret_decks: bool,
    /// The zone a unit is sent to when a played card replaces it on a full board (the ruleset's `replace_on_play`).
    pub replace_on_play: Option<String>,
    /// The format files of the pack (ban lists with a version).
    pub formats: Vec<FormatInfo>,
    pub decks: Vec<DeckInfo>,
    pub cards: Vec<CardInfo>,
    /// The pack's board layout (`ruleset/layout.json`, already checked), or none: the interface then draws its generic board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<tcggym_engine::layout::Layout>,
    /// The pack's card-face hints (`ruleset/card_face.json`, already checked), or none: the interface then draws its generic card face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_face: Option<tcggym_engine::card_face::CardFace>,
    /// What the player may be told about the pack's art source (`ruleset/art_source.json`): never the address template.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art_source: Option<ArtSourceInfo>,
    /// The pack's written rules (Markdown), for packs that ship a `RULES.md`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules_markdown: Option<String>,
}

/// The shown part of an art source: its title, notice and limits. The address template stays on the Rust side.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArtSourceInfo {
    pub title: String,
    pub notice: Option<String>,
    pub extension: String,
    pub max_bytes_per_image: u64,
}

/// How many card images of the pack are already in a folder.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArtStatus {
    pub total: usize,
    pub present: usize,
}

pub(crate) fn support_name(s: SupportStatus) -> &'static str {
    match s {
        SupportStatus::Verified => "verified",
        SupportStatus::NeedsBlock => "needs-block",
        SupportStatus::NotStarted => "not-started",
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct StartRequest {
    pub pack_id: String,
    /// One deck id per seat.
    pub decks: Vec<String>,
    pub human_seat: usize,
    /// Optional fixed seed (advanced). Without it the app picks a fresh random seed and keeps it
    /// private until the game ends.
    pub seed: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LogEntry {
    pub seat: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// The human must choose.
    YourMove,
    /// A program must move (call `program_move`).
    WaitingForOpponent,
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OutcomeReason {
    CounterLoss { counter: String },
    DeckOut,
    TurnLimit,
    DamageOut,
    Loop,
    Conceded,
    /// A card's effect made a player win (rule 1-2-5).
    Effect,
    /// A player reached the target score (or won the single scored hand).
    Score,
}

/// Shown once a game is over. This is where the seed is revealed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub winner: Option<usize>,
    pub reason: OutcomeReason,
    pub turn: u32,
    pub seed: String,
    pub decks: Vec<String>,
    /// The seat that gave up, when the game ended by a concession.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conceded_by: Option<usize>,
}

/// One end of a card move: where the card was or is. Zone names and seats are public structure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MoveEnd {
    pub seat: usize,
    pub zone: String,
    /// The unit the card is attached to (given only when the viewer sees that unit).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<tcggym_engine::state::Handle>,
}

/// A card that changed zone in one step, as the viewer may know it. Only for animation: it never names a card the
/// viewer cannot see (`handle` is `None` then, and the card is drawn as a back).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MoveView {
    pub from: MoveEnd,
    pub to: MoveEnd,
    pub handle: Option<tcggym_engine::state::Handle>,
    /// The viewer could see the card before the move / can see it after.
    pub face_from: bool,
    pub face_to: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FinalZones {
    pub hand: Vec<String>,
    pub life: Vec<String>,
    pub deck: Vec<String>,
}

impl FinalZones {
    /// Read the three piles in engine order (index zero is the top).
    /// Call only for a completed match. Nothing is added to player observations.
    pub fn from_finished(state: &tcggym_engine::State) -> Vec<Self> {
        let game = state.game();
        let rules = &game.ruleset;
        state.save().players.iter().map(|player| {
            let ids = |zone: usize| player.zones[zone].iter().map(|card| card.card.clone()).collect();
            Self {
                hand: ids(rules.roles.hand),
                life: rules.damage_zone.map(ids).unwrap_or_default(),
                deck: ids(rules.roles.library),
            }
        }).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameSnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_zones: Option<Vec<FinalZones>>,
    pub game_id: u32,
    pub pack_id: String,
    pub human_seat: usize,
    pub status: Status,
    pub observation: Observation,
    /// Entries added by the call that produced this snapshot.
    pub log: Vec<LogEntry>,
    /// The cards that changed zone in the step that produced this snapshot (empty for a new or resumed game).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<MoveView>,
    pub outcome: Option<Outcome>,
}

/// What a saved game or a replay is called in a list: the game, who played and how far it got or how it ended.
/// The interface adds the date and never shows internal identifiers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingLabel {
    /// The game's display name.
    pub game: String,
    /// Seat names in seat order (`You` and `Built-in program`, or `Player 1` and `Player 2`).
    pub players: Vec<String>,
    /// A saved game's progress (`Hand 3, You 40-25`) or a replay's result (`You won 357-76`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveInfo {
    pub id: String,
    pub pack_id: String,
    pub decks: Vec<String>,
    pub human_seat: usize,
    pub turn: u32,
    /// Seconds since 1970 (file time), if the system gave it.
    pub modified: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<ListingLabel>,
    /// The app's own game modes only (`program`, `friend`, `ranked`, `solo`), so each mode can offer
    /// Continue. Older app saves list as `program`; other saves have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// The format played, when the save recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Each seat's leader name in seat order (leaders are face up from the start), when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaders: Option<Vec<Option<String>>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayListing {
    pub id: String,
    pub pack_id: String,
    pub decks: Vec<String>,
    pub steps: usize,
    pub modified: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<ListingLabel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ReplaySource {
    /// A replay in the app's own replay folder.
    Saved { id: String },
    /// Any replay file on disk.
    Path { path: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReplayInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    pub replay_id: u32,
    pub pack_id: String,
    pub decks: Vec<String>,
    pub total_steps: usize,
    pub players: usize,
    pub outcome: Option<Outcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReplayFrame {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_zones: Option<Vec<FinalZones>>,
    pub replay_id: u32,
    pub step: usize,
    pub total_steps: usize,
    /// The table as the chosen seat saw it after `step` choices.
    pub observation: Observation,
    /// Every event up to this step, described for the chosen seat.
    pub log: Vec<LogEntry>,
}
