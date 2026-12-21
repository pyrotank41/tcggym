// Wire types. They mirror the Rust side: the engine's own `Choice`, `View` and `Observation`
// (serde names, snake_case fields) and the app layer's DTOs (crates/tcggym-app/src/dto.rs).
// 64-bit seeds are strings.

export type Handle = number;

export type AttackTarget = { kind: "player"; seat: number } | { kind: "unit"; card: Handle };

export type Choice =
  | { type: "end-phase" }
  | { type: "play"; action: number; card: Handle }
  | { type: "attack"; action: number; attacker: Handle; target: AttackTarget }
  | { type: "select"; card: Handle }
  | { type: "answer"; yes: boolean }
  | { type: "pass" }
  /** Attach the pool card `card` to your unit `target`. */
  | { type: "attach"; action: number; card: Handle; target: Handle }
  /** In a response window: change the target of the attack to your unit `card`. */
  | { type: "redirect"; card: Handle }
  /** In a response window: discard the hand card `card` for its counter bonus. */
  | { type: "counter"; card: Handle }
  | { type: "counter-to"; card: Handle; target: Handle }
  /** Setup question: this seat moves first. */
  | { type: "seat"; seat: number }
  /** Trigger ordering: resolve this effect of this card next. */
  | { type: "trigger"; card: Handle; effect: number }
  /** Start the activate ability `effect` of your unit `card` (its cost is paid at once). */
  | { type: "activate"; card: Handle; effect: number }
  /** "Choose one" question: carry out option `index` (0 is the first). */
  | { type: "mode"; index: number };

export interface StatMod {
  stat: string;
  amount: number;
  /** A temporary bonus that ends with the battle in progress instead of the turn (left out otherwise). */
  until_battle?: boolean;
  /** A lasting bonus: expires at the start of this turn unless `until_end_phase` is set. */
  until_turn?: number;
  until_end_phase?: boolean;
}
export interface CardView {
  handle: Handle;
  id: string;
  rested: boolean;
  /** The card lies face up (set only when true), even inside a zone whose other cards are hidden. */
  face_up?: boolean;
  mods: StatMod[];
  /** Cards attached to this one (resource cards spent on it); visible with it. */
  attached?: CardView[];
  /** The turn the card arrived on the board (0: never). */
  entered?: number;
  /** For units (board and leader zone) and the viewer's own hand: every stat as it is now, continuous effects included. */
  effective?: StatMod[];
  /** For units: the names of every keyword flag the unit has now (printed, granted for a while, or given by an effect). */
  flags?: string[];
  /** Flags granted for a while (until the end of the turn, of the battle when `until_battle`, or of turn `until_turn`). */
  grants?: { flag: string; until_battle?: boolean; until_turn?: number; until_end_phase?: boolean }[];
  /** Base values set by effects (`amount` is the value), ending at the start of turn `until_turn`. */
  bases?: StatMod[];
}
/** A card lying face up inside a zone whose contents are otherwise hidden; `pos` 0 is the top. */
export interface FaceUpCard {
  pos: number;
  card: CardView;
}
export interface ZoneView {
  name: string;
  count: number;
  /** null: the viewer may not see the contents, only the count. */
  cards: CardView[] | null;
  /** Face-up cards of a zone that is otherwise hidden. */
  face_up?: FaceUpCard[];
}
export interface CounterView {
  name: string;
  value: number;
}
export interface PlayerView {
  seat: number;
  alive: boolean;
  counters: CounterView[];
  zones: ZoneView[];
  /** Rules the player is bound by for a while (a `player-rule` block of `card`, effect `effect`, action `action`), until turn `until_turn` starts. */
  rules?: { card: string; effect: number; action: number; controller: number; until_turn: number; until_end_phase?: boolean }[];
  /** Effects of the player kept for the end of the turn ("at the end of this turn, ..."), in the order they were made. `source`/`chosen`
   *  are null when the card lies where the viewer may not look (`hidden`). */
  delayed?: { card: string; effect: number; action: number; source: Handle | null; chosen?: Handle; hidden?: boolean; turn: number }[];
  /** What happened to the player this turn that a condition reads: an Event `card` activated, the card `card` K.O.'d, or the unit
   *  `unit` battled the card `card` of seat `other`. */
  /** Turns the player takes right after this one ("take an extra turn after this one"). */
  extra_turns?: number;
  turn_log?: { kind: "activated" | "ko" | "battled" | "revealed"; card: string; unit?: Handle; other: number }[];
}
export type OptionView =
  | { kind: "yes" }
  | { kind: "no" }
  | { kind: "pass" }
  | { kind: "card"; card: Handle; seat: number; zone: string; id: string | null }
  /** Block: redirect the attack to this unit of yours. */
  | { kind: "redirect"; card: Handle; seat: number; zone: string; id: string | null }
  /** Counter: discard this card; `bonus` is the defence it adds. */
  | { kind: "counter"; card: Handle; seat: number; zone: string; id: string | null; bonus: number }
  | { kind: "counter-to"; card: Handle; seat: number; zone: string; id: string | null; bonus: number; target: Handle }
  /** Setup question: this seat moves first. */
  | { kind: "seat"; seat: number }
  /** Trigger ordering: this effect of this card next (`id` null: a card the viewer cannot see). */
  | { kind: "trigger"; card: Handle; effect: number; id: string | null }
  /** "Choose one" question: option `index` (0 is the first). */
  | { kind: "mode"; index: number; card_id?: string; source?: Handle; effect?: number; process?: "expire" | "resolve" }
  | { kind: "missing" };
export interface PromptView {
  purpose: string;
  options: OptionView[];
  give_rested?: { target: Handle; cards: Handle[]; max?: number };
  /** A `resource-pick` question: a rule rested (`rest`), set active (`ready`), gave (`give`) or returned (`return`) `left` more
   *  resource cards of seat `owner`, and some of them differ; the options are one card of each kind. */
  resource_pick?: ResourcePickView;
}
export interface ResourcePickView {
  /** Eligible pool cards before provisional rest, only for the player paying a cost. */
  payment_cards?: Handle[];
  kind: "rest" | "ready" | "give" | "return";
  owner: number;
  left: number;
}
export type EndReason = { kind: "counter-loss"; counter: string } | { kind: "deck-out" } | { kind: "turn-limit" } | { kind: "damage-out" } | { kind: "loop" } | { kind: "effect" }
  /** A player reached the target score (or won the single scored hand) of a rules-family game. */
  | { kind: "score" };
export interface GameResult {
  winner: number | null;
  reason: EndReason;
}
export interface View {
  viewer: number;
  turn: number;
  active: number;
  phase: string;
  decision_maker: number | null;
  result: GameResult | null;
  players: PlayerView[];
  prompt: PromptView | null;
  legal_choices: Choice[];
  /** Shared table zones of a rules-family game (for example `stock` and `discard`), in order. Left out when empty. */
  table?: ZoneView[];
  /** The viewer's own best arrangement of their hand right now (rules-family games with melds, while a hand is in progress). */
  melds?: MeldsView | null;
  /** The most recent finished or finishing hand of a multi-hand game; it stays until the next hand finishes. */
  round?: RoundView | null;
  /** Public facts about the hand in progress (rules-family games): its number, the dealer, the target score and the knock limit. */
  deal?: DealView | null;
  /** Final scoring of a to-score match, only once the match is over. */
  tally?: TallyView | null;
}
export interface DealView {
  /** 1-based number of the hand in progress. */
  hand: number;
  dealer: number;
  /** Points that end the match; null plays a single scored hand. */
  target_score: number | null;
  /** The most deadwood a player may knock with. */
  knock_limit: number;
}
export type MeldKind = "set" | "run";
/** One meld: `laid_off` are the cards the other player added to it (only in a hand summary). */
export interface MeldView {
  kind: MeldKind;
  cards: CardView[];
  laid_off?: CardView[];
}
export interface MeldsView {
  melds: { kind: MeldKind; cards: CardView[] }[];
  deadwood: CardView[];
  deadwood_points: number;
}
export interface RoundSeatView {
  seat: number;
  melds: MeldView[];
  deadwood: CardView[];
  deadwood_points: number;
  /** The seat's cards are public in this summary. */
  revealed: boolean;
}
export interface ScoreLine {
  seat: number;
  label: string;
  points: number;
}
export type RoundStatus = "laying-off" | "scored" | "void";
export interface RoundView {
  /** 1-based number of the hand this describes. */
  hand: number;
  dealer: number;
  status: RoundStatus;
  knocker: number | null;
  gin: boolean;
  /** The face-down knock discard, public once a player knocked. */
  knock_card: CardView | null;
  /** Index = seat. */
  seats: RoundSeatView[];
  /** Empty until the hand is scored. */
  lines: ScoreLine[];
  /** The scorer of this hand (null for a void hand). */
  winner: number | null;
  /** Points awarded this hand. */
  points: number;
  /** Match scores after this hand. */
  scores: number[];
}
export interface TallySeat {
  seat: number;
  points: number;
  hands_won: number;
  line_bonus: number;
  game_bonus: number;
  total: number;
}
export interface TallyView {
  target: number;
  seats: TallySeat[];
  shutout: boolean;
}
export interface TriggerObs {
  source: Handle | null;
  detail: { card: string; effect: number; chosen?: Handle } | null;
}
export type PendingObs =
  | { kind: "effect"; player: number; source: Handle | null; detail: unknown | null }
  | { kind: "attack-cost"; player: number; action: number; attacker: Handle; target: AttackTarget; left: number }
  | { kind: "attack-payment"; player: number; action: number; attacker: Handle | null; target: AttackTarget | null; flags: number[]; legacy_discard: number; cursor: { part: number; sub: number; chosen: Handle | null }; chosen_hidden?: boolean }
  | {
      kind: "battle";
      player: number;
      source: Handle;
      target: { kind: "player"; seat: number } | { kind: "unit"; card: Handle };
      action: number;
      /** Defence added by counters so far (public: counters are discarded face up). */
      bonus?: number;
      redirects?: number;
      step?: number;
    }
  | { kind: "setup"; step: number; pos: number }
  | { kind: "order"; player: number; chosen: TriggerObs[]; rest: TriggerObs[] }
  /** A player is deciding whether to use the effects of a card just taken from their damage zone
   *  (asked for every taken card). `source` and `card` are null when the viewer may not see it. */
  | { kind: "taken"; player: number; source: Handle | null; card: string | null }
  | { kind: "finish-taken"; player: number; source: Handle }
  | { kind: "clear-reveals"; cards: Handle[] }
  | { kind: "damage-triggers"; visible: [number, TriggerObs][] }
  | { kind: "destroy-group"; remaining: [number, Handle][]; confirmed: [number, Handle][] }
  /** A card is about to enter play and the board is full: its player chooses a unit to send away. `card`/`id` are null when the viewer may not see the card. */
  /** A card on the field would leave it and a replacement effect of its owner may apply (rule-based "instead"). */
  | { kind: "replace"; player: number; target: Handle; leaving: { kind: "destroyed-in-battle" | "destroyed-by-effect" | "ko-battle" | "ko-effect" | "rest" } | { kind: "move"; to: number; top?: boolean; face_up?: boolean; private?: boolean; reveal?: boolean } | { kind: "damage"; n: number; dealer: number; hit_by?: Handle; discard_damage_cards?: boolean }; tried?: number; payment?: boolean; applying?: boolean }
  /** The rest of a damage dealt one point at a time (`left` points still to deal; public). */
  | { kind: "damage"; player: number; left: number; discard_damage_cards?: boolean; banish?: boolean; was_empty?: boolean }
  | { kind: "enter"; player: number; card: Handle | null; id: string | null; action: number | null; fire_play: boolean }
  | { kind: "window"; window: number; actor: number; responders: number[]; pos: number; passes: number; depth?: number };
export interface KnownOrder {
  zone: string;
  /** From the top to the bottom of the zone; they are its last cards. */
  cards: { handle: Handle; id: string }[];
}
export interface Observation {
  format: number;
  ruleset_id: string;
  ruleset_version: string;
  pack_id: string;
  pack_version: string;
  pack_hash: string;
  /** The deck of each seat. With secret deck lists only the viewer's own is named (the others are null). */
  decks: (string | null)[];
  phase_started: boolean;
  actions_this_turn: number;
  /** The seat that moves first. */
  first_seat?: number;
  /** How many turns each seat has started. */
  turns_taken?: number[];
  /** The last phase is over and end-of-turn effects are resolving (left out when false). */
  ending?: boolean;
  /** Activate abilities used this turn. */
  used?: ({ scope: "card"; handle: Handle; effect: number } | { scope: "name"; card: string; effect: number })[];
  pending: PendingObs[];
  revealed_buffer?: Handle[];
  cost_reveals?: Handle[];
  /** The cards an "up to N" bonus under way has picked so far (left out when none). */
  picked?: Handle[];
  exposed: Handle[][][];
  /** What the viewer has learned about the order of the bottom of their own hidden zones. */
  known_order?: KnownOrder[];
  view: View;
}

// ----- app layer -----

export type PackSource = { kind: "onepiece" } | { kind: "gin-rummy" } | { kind: "folder"; path: string } | { kind: "private"; name: string };

/** A private pack folder the app found (shown only when it exists). */
export interface PrivatePackListing {
  /** Saves and replays use this manifest ID, not the folder name. */
  pack_id?: string;
  name: string;
  /** The game id of its manifest, for example `onepiece`. */
  game: string;
  /** The display name from its manifest, if it has one. */
  title?: string;
}

export interface ZoneInfo {
  name: string;
  visibility: "owner" | "public" | "hidden";
  capacity: number | null;
}
export interface CounterInfo {
  name: string;
  initial: number;
  max: number | null;
}
export interface RolesInfo {
  library: string;
  hand: string;
  trash: string;
  board: string;
  /** Public zone for a player's primary unit, if the game uses one. */
  primary_unit?: string | null;
  /** Older bridges used this field for `primary_unit`. */
  leader?: string | null;
  /** The resource deck zone, if the game has one. */
  resource_deck?: string | null;
  resources?: string | null;
  /** A public play zone whose support cards do not attack. */
  support_zone?: string | null;
  stage?: string | null;
}
export interface KindInfo {
  name: string;
  play_to: string;
}
export interface AttachInfo {
  pool: string;
  stat: string;
  bonus: number;
  max_per_unit: number;
  /** The bonus counts only during its owner's turn. */
  owner_turn_only?: boolean;
}
export interface EffectInfo {
  /** Required turn relative to this effect's controller, if unconditional. */
  owner_turn?: boolean;
  /** Static action cues in the engine's action order, relative to the effect owner. */
  steps?: string[];
  trigger: string;
  optional: boolean;
  /** What using the effect costs, if anything: `amount` of a counter, or (kind `rest`) that many tired cards of a zone. */
  cost: CostInfo | null;
  /** For effects that react to an event about another card (`when`): whose cards (`self`, `opponent`, `any`) and the filter in words. */
  when_side?: "self" | "opponent" | "any" | null;
  when?: string | null;
  /** An activate ability limited to once per turn: per card or per card name. */
  once?: "card" | "name" | null;
}
/** `counter`: pay a counter; `rest`: tire cards of a zone; `discard`: discard cards from your hand; `tire-self`: tire the card itself;
 *  `return`: return attached resources to the resource deck; `return-active`: return untired resources from the pool;
 *  `return-chosen`: return `amount` resources of your field, each of your choice (`filter` "or more": then as many more as you like);
 *  `move-self`: move the card itself to the zone `counter`; `mill`: trash `amount` cards from the top of the library;
 *  `life`: move `amount` cards from the damage zone (`filter`: top, bottom or top or bottom) to the zone `counter`;
 *  `choose`: choose `amount` of your cards (`filter`) and do `counter` to them (`remove`, `rest`, `reveal`, `move:<zone>`,
 *  `bonus:<stat>:<amount>`); `multi:a+b`: several of these together (the first is described). */
export interface CostInfo {
  counter: string;
  amount: number;
  kind?: CostKind;
  /** A discard cost: which cards may be discarded, in words (absent when any card will do). */
  filter?: string;
  /** Several costs: every part in order. */
  parts?: CostInfo[];
}
export type CostKind = "counter" | "rest" | "discard" | "tire-self" | "return" | "return-active" | "return-chosen" | "move-self" | "mill" | "buffer-cards" | "buffer-all" | "turn-buffer" | "life" | "choose" | "detach-chosen" | `multi:${string}` | `either:${string}`;
export interface WindowInfo {
  name: string;
  /** Set when the responder may step a unit in front of the attack: does that unit become tired, how often. */
  redirect: { rest: boolean; limit: number } | null;
  counter: boolean;
  /** Who is asked: the player who took the action, the defender, or the opponents. */
  responders?: "actor" | "defender" | "opponents";
  /** The step is skipped when the attacker cannot be blocked. */
  skipped_by_unblockable?: boolean;
  /** Opens only when a response card was played in another window. */
  nested?: boolean;
}
export interface FlagInfo {
  name: string;
  meaning: "haste" | "unblockable" | "double-hit" | "discard-damage-cards" | "banish" | "cannot-attack" | "cannot-block" | "cannot-be-destroyed-in-battle" | "cannot-be-destroyed-by-effects" | "cannot-be-targeted" | "haste-units" | "attack-any-unit" | "keyword" | "skip-refresh" | "cannot-be-destroyed-by-opponent-effects" | "cannot-leave-by-opponent-effects" | "cannot-be-rested" | "cannot-be-rested-by-opponent-effects" | "no-play-by-effect" | "effects-negated" | "attribute" | "attack-cost" | "attack-cost-discard";
}
export interface DeckInfo {
  id: string;
  name: string;
  size: number;
  cards: [string, number][];
}
export type SupportStatus = "verified" | "needs-block" | "not-started";
export interface SupportInfo {
  status: SupportStatus;
  missing: string[];
  reopened: boolean;
}
export interface CardInfo {
  id: string;
  name: string;
  kind: string;
  stats: Record<string, number>;
  text: string;
  colors: string[];
  traits: string[];
  /** A free-form attribute word (for example a damage type). */
  attribute?: string | null;
  rarity: string | null;
  block?: string | null;
  response_only: boolean;
  support: SupportInfo;
  /** The card's effects, in file order (missing in older or fake packs). */
  effects?: EffectInfo[];
  /** The card's keyword flags. */
  flags?: string[];
  /** How many continuous effects the card has. */
  continuous?: number;
  /** Officially revealed but not yet released (beta rules only): legal only in the Preview format. */
  preview?: boolean;
  /** A format's resource variant only: the bonus it gives when attached (instead of the attach action's). */
  attach_bonus?: number;
  /** A format's resource variant only: the format that adds it to decks. Deck lists never name it. */
  supplied_by?: string;
  /** A format's resource variant only: always the next card taken from the resource deck. */
  resource_first?: boolean;
}
/** How the cards of a zone are drawn in a board layout. */
export type LayoutDraw = "fan" | "stack" | "row" | "pile";
export interface LayoutPlacement {
  zone: string;
  col: number;
  row: number;
  col_span?: number;
  row_span?: number;
  draw: LayoutDraw;
  slots?: number;
  card_size?: number;
  rest?: "rotate" | "fade";
  align?: "start" | "center" | "end";
  label?: boolean;
  /** How a card that is not resting is turned (default upright). */
  orientation?: "upright" | "sideways";
  /** The most a card may be covered by its neighbour (0 to 0.9); the app overlaps only as much as needed. */
  overlap?: number;
  /** Draw attached cards under their unit (`under`: narrow strips below it), or ONE card `behind` it shifted equally right and down with a count. */
  attached?: "under" | "behind";
  /** How far the zone hangs outside the board's edge, in card widths (first or last column only). */
  overhang?: number;
}
/** The parts of a sidebar of the page (the pack only orders them). */
export type LayoutSection = "opponent_hand" | "log" | "hand" | "preview" | "prompt" | "controls" | "session";
export interface LayoutSidebars {
  left?: LayoutSection[];
  right?: LayoutSection[];
}
/** The pack's board layout (`ruleset/layout.json`): one seat's half of the table as a grid; the other seat's half is this turned half a circle. */
export interface BoardLayout {
  layout_version: number;
  columns: number[];
  rows: number[];
  zones: LayoutPlacement[];
  /** The page around the board; absent: the default arrangement. */
  sidebars?: LayoutSidebars;
  /** `natural`: every row is one card tall and the board takes the shape its cards need; default `fill`. */
  fit?: "fill" | "natural";
  /** How the hand section draws the hand: a `grid` (default) or ONE overlapped `row` with a pop-up. */
  hand_style?: "grid" | "row";
}
export interface PackInfo {
  pack_id: string;
  pack_version: string;
  game: string;
  /** The display name from the pack's manifest, if it has one (else show `game`). */
  title?: string;
  ruleset_id: string;
  ruleset_version: string;
  rules_source: string;
  official_rules?: boolean;
  official_format?: string | null;
  license: string;
  /** "own-faces", "local-folder" or "player-source". */
  art: string;
  bundled: boolean;
  /** Resolved by the engine from the manifest. Missing means local play only. */
  online_rooms?: boolean;
  supports_rewind?: boolean;
  /** Display the game maker’s unofficial label beside the title. */
  unofficial?: boolean;
  life_tiebreaks?: boolean;
  players: number;
  stats: string[];
  zones: ZoneInfo[];
  counters: CounterInfo[];
  roles: RolesInfo;
  kinds: KindInfo[];
  phases: string[];
  deck_min: number;
  deck_max: number;
  max_copies: number;
  turn_limit: number;
  /** The zone whose cards are lost when a player takes damage (life as cards), if any. */
  damage_zone?: string | null;
  /** The attach action (attached resources), if the ruleset has one. */
  attach?: AttachInfo | null;
  /** The ruleset's response windows (missing in older or fake packs). */
  windows?: WindowInfo[];
  /** The ruleset's keyword flags. */
  flags?: FlagInfo[];
  /** Deck lists are secret: an observation names only the viewer's own deck. */
  secret_decks?: boolean;
  /** Where a unit goes when a played card replaces it on a full board. */
  replace_on_play?: string | null;
  /** Format files: dated ban lists. */
  formats?: FormatInfo[];
  decks: DeckInfo[];
  cards: CardInfo[];
  /** The board layout, if the pack has one (absent: the generic board). */
  layout?: BoardLayout | null;
  /** The built-in rules family the ruleset names (for example `knock-rummy`), if any; such games have no phases or actions of their own. */
  family?: string;
  /** The pack's own rules text (its RULES.md), Markdown, if it ships one. */
  rules_markdown?: string;
  /** The card-face hints, if the pack has them (absent: the generic card face). */
  card_face?: CardFaceHints | null;
  /** Where the player may fetch card images from, if the pack names a source (never the address itself). */
  art_source?: ArtSourceInfo | null;
}

/** A format file: a dated ban list, or an opt-in test format (`beta`). */
export interface FormatInfo {
  name?: string;
  allow_preview?: boolean;
  block_errors?: Record<string, string>;
  effective_on?: string | null;
  rules_version?: string | null;
  restricted?: [string, number][];
  id: string;
  version: string;
  banned: string[];
  banned_pairs?: [string, string][];
  /** An opt-in test format (only with the beta rules): never a default, never ranked. */
  beta?: boolean;
  /** Short notes for players (for example readings still to be confirmed). */
  notes?: string[];
  /** Resource cards the format swaps into every deck. */
  resource_variants?: { card: string; kind: string; copies: number }[];
}

/** `ruleset/art_source.json`, the part the interface may show. */
export interface ArtSourceInfo {
  title: string;
  notice?: string | null;
  extension: string;
  max_bytes_per_image: number;
}

/** `ruleset/card_face.json`: which stat plays which part on a card face, frame colours by colour word, resource kinds. Display data only. */
export interface CardFaceHints {
  card_face_version: number;
  stats?: { cost?: string; power?: string; response_bonus?: string; alternate_badge?: string; counter?: string; life?: string };
  /** Colour word of a card -> `#rrggbb`. */
  colors?: Record<string, string>;
  /** Kinds drawn as resource cards. */
  resource_kinds?: string[];
  /** The game's own words for the taken-card moment (absent: the generic words "trigger" and "no trigger"). */
  terms?: { trigger?: string; trigger_none?: string };
  /** `whole-card`: the card images are scans of the entire card (the face shows only the image and live overlays). Default `art-window`. */
  art_covers?: "art-window" | "whole-card";
}

/** One end of a card move. */
export interface MoveEnd {
  seat: number;
  zone: string;
  /** The unit the card is attached to (given only when the viewer sees that unit). */
  host?: Handle;
}
/** A card that changed zone in one step, as the viewer may know it. Hidden cards have no `handle` and are drawn as backs. */
export interface MoveView {
  /** Public counter amount confirmed by the viewer’s match log, when known. */
  counterValue?: number;
  from: MoveEnd;
  to: MoveEnd;
  handle?: Handle | null;
  /** The viewer could see the card before the move / can see it after. */
  face_from: boolean;
  face_to: boolean;
}

export interface StartRequest {
  pack_id: string;
  /** One deck id per seat. */
  decks: string[];
  human_seat: number;
  /** Advanced: a fixed seed (decimal text). Left out, the app picks a private random one. */
  seed?: string | null;
}
export interface LogEntry {
  /** Seat-scoped position attached to a referee log entry. */
  revision?: number;
  seat: number;
  text: string;
}
export type Status = "your-move" | "waiting-for-opponent" | "over";
export type OutcomeReason = { kind: "abandoned" } | { kind: "counter-loss"; counter: string } | { kind: "deck-out" } | { kind: "turn-limit" } | { kind: "damage-out" } | { kind: "loop" } | { kind: "timeout"; cutoff: string; comparison: string } | { kind: "conceded" } | { kind: "effect" } | { kind: "score" };
export interface Outcome {
  winner: number | null;
  reason: OutcomeReason;
  turn: number;
  /** Only local full-game archives reveal the deal. */
  seed?: string;
  decks: string[];
  /** The seat that gave up, when the reason is `conceded`. */
  conceded_by?: number;
}
export interface FinalZones {
  /** Unordered original recipe. When present, deck contains remaining cards, next draw first. */
  deck_list?: string[];
  hand: string[];
  life: string[];
  deck: string[];
}
export interface RoomAdmission { address?: string; game_id: number; code: string; seat: number; board?: PackInfo }
export interface RoomGame { manifest?: RoomManifest; program_deck?: RoomDeck; version: string; format?: string; requested_program?: string }
export type RoomTimer = { preset: "off" } | { preset: "store" } | { preset: "championship" } | { preset: "custom"; minutes: number };
export interface RoomClock {
  timer: RoomTimer;
  elapsed_ms: number;
  spent_ms: [number, number];
  grace_ms: number[];
  paused: boolean;
  overtime_turn: number | null;
}
export type ProgramDeck = { id: string; name: string; deck: Pick<LocalDeck, "cards"> };
export type RoomDeck = string | Pick<LocalDeck, "cards">;
export interface RoomAnnotation {
  seat: number;
  program_id?: string;
  timestamp_ms: number;
  turn: number;
  revision: number;
  /** Number of public log entries before this message. */
  after: number;
  message: { id: number; text: string; name?: string; action?: { label: string; url: string } };
}
export interface RoomChat {
  chat_enabled?: boolean;
  messages?: RoomAnnotation[];
}
export type RewindAction =
  | { kind: "ask"; revision: number; target_revision: number }
  | { kind: "accept" | "decline" | "cancel" | "mute"; request: string };
export interface RewindEvent {
  requested_by: number;
  from_revision: number;
  target_revision: number;
  to_revision: number;
}
export interface RewindView {
  revision: number;
  timeline: number[];
  turn_starts?: number[];
  remaining: number | null;
  cooldown_ms: number;
  pending: { mine: boolean; target_revision: number; request: string; left_ms: number; description: string } | null;
}
export interface RoomPreview { rewind: boolean; rewind_limit?: number | null; manifest: RoomStatus["manifest"]; timer: RoomTimer | null }
export type RoomManifest = RoomStatus["manifest"];
export interface SessionSetup {
  manifest: RoomManifest;
  timer: RoomTimer;
  rewind: boolean;
  rewind_limit: number | null;
  post_game_reveal: boolean;
}
export interface SessionGame { code: string; beta: boolean; winner: number | null; reason: string; setup: SessionSetup }
export interface SessionView {
  program_id?: string | null;
  game_count?: number; content_version?: number; messages?: RoomAnnotation[];
  id: string; names: (string | null)[]; score: number[]; games: SessionGame[];
  setup: SessionSetup; beta: boolean; present: boolean; ending: string | null;
  idle_ms: number; break_ms: number; offer_ms: number; next: string | null;
  offer: { share_record?: boolean; reply?: RoomStatus["invite_status"]; id: string; from: number; setup: SessionSetup; beta: boolean } | null;
}
export type SessionAction =
  | { kind: "offer"; setup: SessionSetup; deck: RoomDeck; program_deck?: RoomDeck; share_record?: boolean }
  | { kind: "accept"; offer: string; deck: RoomDeck }
  | { kind: "cancel"; offer: string }
  | { kind: "message"; id: number; text: string }
  | { kind: "stay" | "leave" };
export interface RoomStatus extends RoomChat {
  program_deck?: RoomDeck;
  session_id?: string;
  names?: (string | null)[];
  rewind?: boolean;
  rewind_limit?: number | null;
  lobby_ms?: number;
  peer_away?: boolean;
  take_back?: RewindView;
  rewind_events?: RewindEvent[];
  invite_status?: { message?: string; action?: { label: string; url: string } } & (
    | { state: "queued"; position?: number }
    | { state: "declined"; reason: "not_invited" | "at_capacity" | "daily_limit" | "unavailable" | "unsupported" }
    | { state: "declined"; reason: "update_required"; component?: "app" | "card_list" | "rules" });
  chosen_by?: string;
  post_game_reveal?: boolean;
  program_id?: string;
  own_deck: RoomDeck;
  generation: number;
  joined: boolean[];
  ready: boolean[];
  invite: string | null;
  started: boolean;
  programs: ({ program_name: string; level: string } | null)[];
  manifest: { protocol: number; engine: string; pack: string; pack_version: string; catalog: string; ruleset: string; rules_version: string; format: string | null };
  clock: RoomClock;
  time_budget_ms: number | null;
}
export interface GameSnapshot {
  /** `format`: the room's format, so the board shows the format's own spots from the start. */
  online?: RoomChat & { rewind?: boolean; take_back?: RewindView; session_id?: string; names?: (string | null)[]; revision: number; clock?: RoomClock; programs?: RoomStatus["programs"]; format?: string | null };
  final_zones?: FinalZones[];
  /** Opponent's sorted final hand, life and full original deck list in a finished room. */
  post_game_reveal?: FinalZones;
  game_id: number;
  pack_id: string;
  human_seat: number;
  status: Status;
  observation: Observation;
  /** Entries added by the call that produced this snapshot. */
  log: LogEntry[];
  /** The cards that changed zone in the step that produced this snapshot (absent: none). Only for animation. */
  moves?: MoveView[];
  outcome: Outcome | null;
  hub?: Pick<HubOptions, "match_id" | "mode" | "level" | "format" | "player_names"> & { rules_version?: string };
  leaders?: (string | null)[];
}
/** How a saved game or a replay is named in a list: the game, who played and how far it got or how it ended. */
export interface ListingLabel {
  game: string;
  /** Seat names in seat order ("You" / "Built-in program", or "Player 1" / "Player 2"). */
  players: string[];
  /** A save's progress ("Hand 3, 40–25") or a replay's result ("You won 357–76"). */
  detail?: string;
}
export interface SaveInfo {
  id: string;
  pack_id: string;
  decks: string[];
  human_seat: number;
  turn: number;
  modified: number | null;
  label?: ListingLabel;
  /**
   * How a saved game of the app's own modes is played, so each mode can offer Continue. Older saves
   * without a mode list as `"program"`. Absent for other saves.
   */
  mode?: GameMode;
  level?: ProgramLevel;
  /** The format the game is played in (its own, or the game's official format). */
  format?: string | null;
  /** Each seat's leader name, in seat order (`null`: none). Leaders are face up from the start. */
  leaders?: (string | null)[];
}
export interface ReplayListing {
  id: string;
  pack_id: string;
  decks: string[];
  steps: number;
  modified: number | null;
  label?: ListingLabel;
}
export type ReplaySource = { kind: "saved"; id: string } | { kind: "path"; path: string };
export interface OnlineHistoryEntry {
  beta?: boolean;
  rewind_enabled?: boolean;
  rewound?: number;
  code: string;
  pack?: string | null;
  finished_at: string;
  seat: number;
  has_program_seat: boolean;
  replay_available: boolean;
  result: { winner: number | null; reason: string | { kind: string }; comparison?: string };
}
export interface ReplayInfo {
  downloaded?: { manifest: RoomStatus["manifest"]; finished_at: string; timer: RoomTimer; board: PackInfo };
  notice?: string;
  onlineSeat?: number;
  original_seat?: number;
  fullRoom?: boolean;
  replay_id: number;
  pack_id: string;
  decks: string[];
  total_steps: number;
  players: number;
  outcome: Outcome | null;
}
export interface ReplayFrame {
  messages?: RoomAnnotation[];
  final_zones?: FinalZones[];
  /** Opponent's sorted final hand, life and full original deck list in a finished room. */
  post_game_reveal?: FinalZones;
  replay_id: number;
  step: number;
  total_steps: number;
  observation: Observation;
  log: LogEntry[];
}

export type ProgramLevel = "rookie" | "regular" | "challenger";
/**
 * `friend`: pass and play on this computer, with a private handover screen between seats.
 * `solo`: one person plays both seats; no handover, the view follows the seat that decides, undo allowed.
 */
export type GameMode = "program" | "friend" | "ranked" | "solo";

export interface LocalDeck {
  id: string;
  name: string;
  cards: [string, number][];
  /** When the deck was last saved (ms since 1970). Older decks have none. */
  edited?: number;
}

export interface DeckRulesInfo {
  base_banned?: string[];
  block_errors?: Record<string, string>;
  leader_kind: string | null;
  colors_match_leader: boolean;
  copies_by_name: boolean;
  banned: string[];
  banned_pairs?: [string, string][];
  restricted: [string, number][];
  official_format: string | null;
  kinds: { kind: string; min: number; max: number; max_copies: number | null }[];
  fixed_cards: [string, number][];
  unlimited: string[];
  leader_counts: Record<string, Record<string, number>>;
  sets: Record<string, string>;
}

export interface HubOptions {
  match_id: string;
  mode: GameMode;
  level: ProgramLevel;
  custom_decks: LocalDeck[];
  format?: string;
  /**
   * Seat names for games on this computer (`friend`, `solo`), in seat order, at most 24 characters each.
   * An empty or missing name stays "Player N". Ignored in other modes.
   */
  player_names?: string[];
}

export interface HubRequest extends StartRequest {
  hub: HubOptions;
}

export interface HandOver {
  game_id: number;
  pack_id: string;
  /** The seat that must take the computer next. */
  handover: number;
  /** Who is playing (no cards): lets a resumed game name the next player. */
  hub?: Pick<HubOptions, "match_id" | "mode" | "player_names">;
}

export type HubUpdate = GameSnapshot | HandOver;

export interface HubCommands {
  hubRules(packId: string): Promise<DeckRulesInfo>;
  validateDeck(packId: string, deck: LocalDeck, format?: string): Promise<void>;
  startHub(request: HubRequest): Promise<HubUpdate>;
  revealSeat(gameId: number): Promise<GameSnapshot>;
  rematchHub(gameId: number, matchId: string): Promise<HubUpdate>;
}

export interface PersonalScore {
  wins: number;
  losses: number;
  draws: number;
  unrated: number;
}
export interface OnlineOpponent extends PersonalScore {
  key: string;
  /** Public directory entry for a registered app, never a player account. */
  program_id?: string | null;
  name: string | null;
  app: boolean;
  games: number;
  sessions: number;
  latest: string;
}
export interface PastGame {
  code: string;
  beta: boolean;
  practice: boolean;
  rewound: number;
  replay_available: boolean;
  finished_at: string;
  format: string | null;
  version: string | null;
  timer: RoomTimer | null;
  turns: number | null;
  elapsed_ms: number | null;
  own_leader: string | null;
  opponent_leader: string | null;
  reason: string;
  outcome: "win" | "loss" | "draw" | "none";
}
export interface PastSession extends PersonalScore {
  key: string;
  latest: string;
  first_game: string;
  games: PastGame[];
}
export type OpponentRecord = PersonalScore & { games: number } & (
  | { dimension: "format" | "opponent"; label: string }
  | { dimension: "deck"; label: { cards: Record<string, number>; leader: string | null } }
);
export interface OpponentsPage { opponents: OnlineOpponent[]; more: boolean }
export interface HeadToHead {
  opponent: OnlineOpponent | null;
  records: OpponentRecord[];
  sessions: PastSession[];
  more: boolean;
}
