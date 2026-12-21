# Pack format 0

A pack describes a card game in JSON. For a working example, open [Pebble Duel](examples/pebble-duel/) alongside this page. To change a card and play a game, follow the [quickstart](QUICKSTART_NEW_GAME.md). The [author guide](GAME_AUTHORS.md) explains how the pieces fit together.

## Files

| Path from the pack root | Purpose |
| --- | --- |
| [manifest.json](examples/pebble-duel/manifest.json) | Identifies the game, pack and rules version. |
| [ruleset/ruleset.json](examples/pebble-duel/ruleset/ruleset.json) | Defines the table, legal plays and ending conditions. |
| [cards/](examples/pebble-duel/cards/) | One JSON file per card. Subdirectories can group sets. |
| [decks/](examples/pebble-duel/decks/) | One starting list per file. Provide at least one to play from the command line. |
| [formats/](../tests/fixtures/onepiece/formats/) | Optional deck restrictions and rule references. |
| [ruleset/layout.json](../tests/fixtures/onepiece/ruleset/layout.json) | Optional board placements. |
| [ruleset/card_face.json](../tests/fixtures/onepiece/ruleset/card_face.json) | Optional card display hints. |

The [loader](../crates/tcggym-engine/src/pack.rs) accepts relative paths with forward slashes and the text of each file. Use unique keys and the exact field names. Unknown fields and duplicate keys produce errors. The command line refuses symbolic links, nesting deeper than eight folders and files larger than 5 MiB.

### Manifest

```json
{
  "game": "pebble",
  "format": 0,
  "pack_id": "pebble-pack",
  "pack_version": "0.1.0",
  "ruleset_version": "0.1.0",
  "rules_source": "Original example game written for the quick-start guide",
  "license": "AGPL-3.0-or-later",
  "title": "Pebble Duel (example)"
}
```

Use a stable `game` identifier and a distinct `pack_id` for each pack. Set `format` to the number zero. The manifest's `ruleset_version` must match the ruleset's `version`. Record the source of your rules and the license for your pack. The optional `title` is 1–80 characters of plain text. Without it the app shows the game ID. The optional `art` field accepts `own-faces` (default), `local-folder` or `player-source`.

The optional top-level boolean `unofficial` defaults to `false`. Use `"unofficial": true` to display the [Unofficial label](GAME_AUTHORS.md#label-an-unofficial-game) beside the game name. This display field is available from engine 0.3.6. It does not change rules or grant capabilities.

The optional boolean `online_rooms` declares support for two-seat rooms. Set it to `true` to opt in. It defaults to `false` except for [legacy declarations](GAMES.md#legacy-room-declarations). The game maker is responsible for [testing compatibility](GAME_AUTHORS.md#online-rooms).

The independent boolean `life_tiebreaks` opts into the tournament clock’s Life scoring. It also defaults to `false` except for those same legacy releases. It requires two seats and a damage zone for each player. It does not enable online rooms.

## The table and the cards

Start the ruleset with `id` and `version`. The engine supports 2–8 seats, with `players` defaulting to 2. Online rooms have two seats. For multiple opponents, `opponents` can be `all-others` or `next-seat`.

| Field | What to declare |
| --- | --- |
| `stats` | Card numbers such as `{"name":"power","min":0}`. An omitted value on a card is zero. A stat's minimum also limits its effective value. |
| `counters` | Numbers per player with `name`, `initial`, optional `min` (default zero) and optional `max`. Changes stop at the bounds. |
| `zones` | One copy per player. Give each a `name` and `visibility` of `public`, `owner` or `hidden`. Add `ordered`, `restable` and `capacity` as needed. |
| `roles` | Point `library`, `hand`, `trash` and `board` at four distinct zones. Make the board restable. Optional roles include `primary_unit`, `resource_deck` and `support_zone`. |
| `kinds` | Name each kind and its `play_to` zone. Use `start_zone` for cards that start outside the library, and `enters_rested` for cards that arrive exhausted. |
| `flags` | Pair the word on the card with its engine `meaning`. |

See the [field aliases](ENGINE_NEUTRALITY.md) when reading older packs.

### Card files

The filename without `.json` must match `id`. Give each card a `name` and a declared `kind`. The `stats` object uses the names from the ruleset. Optional fields include `colors`, `traits`, `attributes`, `rarity`, `also_names`, `flags`, `effects`, `continuous` and `rules`. The `text` field is for readers. Only structured data changes play.

A card may carry `"status": "preview"`: officially revealed but not yet released. No other status exists. A released card has no status.

A `verified` entry names the `ruleset_version`, `date` and optional list of `tests`. Leave it null for an unchecked card. Use the support command to distinguish a missing verification from an unsupported operation.

```sh
cargo run --locked -p tcggym-cli -- support --pack docs/examples/pebble-duel
```

### Decks and formats

A deck has an `id`, `name` and `cards` array of entries like `{"id":"PEB-006","count":1}`. Include starting units and resources. The optional `format` selects a file under `formats/`. Otherwise the ruleset can set `deck_rules.default_format`.

- `deck_rules` requires `min_size`, `max_size` and `max_copies`. The loader caps size and copies at 1,000. Use `kind_limits` for counts by kind, `copies_by_name` to group printings and `colors_match_primary_unit` to check colors. A `banned` list excludes IDs.
- A format has an `id` and `version`. Use `banned` for excluded IDs and `restricted` for objects with `id` and `max`. For dated restrictions, declare `effective_on` and use `from` dates in `dated_bans` or `banned_pairs`. Dates use `YYYY-MM-DD`.
- The manifest can specify `min_engine` as a semantic version. Unsupported engine or pack versions require an app update.
- Give a format an optional display `name`. On each card, `block` is a string such as `"2"` or a set ID. A format with `"legal_blocks": ["2", "3", "X"]` accepts only these exact IDs. Use a nonempty list of distinct IDs. A card without a block fails this check. Omit `legal_blocks` to allow all blocks. Bans and copy limits still apply.
- Use `"rotated_on": {"1": "2026-04-01"}` to explain when a block left a format. Only excluded blocks can have a rotation date. It must be on or before `effective_on`. Each dated file contains the complete eligibility list, including any permanent block IDs.
- Dated formats use `effective_on` (YYYY-MM-DD). Set `partial_catalog` only for a catalog subset that omits some restricted card IDs.
- A preview card is legal only in a format with `"allow_preview": true`. Every other format rejects it with the reason, before checking its block. Only the Preview format of a beta game release sets this flag.
- `"beta": true` marks an opt-in test format, such as an event variant whose rules are still being checked. Apps never choose a beta format by default or for ranked play. `notes` is an optional list of short texts for players, for example readings still to be confirmed.
- `resource_variants` lets a format swap resource cards in every deck that names it. Each entry has an `id`, a `name`, the resource `kind` (a kind that starts in the resource deck), `copies` (default 1), an optional `attach_bonus` and optional `first` and `text`. The loader defines the variant as a card of its own. It replaces that many plain cards of the kind and starts on top of the resource deck. A deck list never names a variant. `attach_bonus` replaces the attach action's `bonus` for that card. With `"first": true` the variant is always the next card taken from the resource deck, even after it returns there. Costs, conditions and counts treat it as one card.
- When a rule rests, readies, gives or returns some resource cards without naming them, and the candidates include different cards, the deciding player answers a `resource-pick` question. They pick one card of each kind at a time. Picking a card of the largest kind fills the rest from that kind. The rule uses the default cards first, and the answer swaps which cards those are. Games without variants never ask this question.
- For a cost, the payer’s first question can include `prompt.resource_pick.payment_cards`. These handles identify the eligible pool cards before payment. The board can show them upright while the player selects exactly `left` cards. With two kinds and one unique card, confirm the payment by submitting the legal representative of the unique card if selected, or the other representative otherwise. Copies of the same kind are interchangeable. When this field is absent, use the regular question. Effects use the regular question too.
- A format can cite a rules document with `rules_version` and `rules_sha256`. These describe the source document. Check the [example format](../tests/fixtures/onepiece/formats/cr-1.2.1.json) against its [pack manifest](../tests/fixtures/onepiece/manifest.json) to see how the version numbers differ.

## Setup and turns

The `setup` array runs before normal play. The `phases` array lists each turn's phases in order. Give each phase a `name`, a list of automatic steps in `auto`, a list of named player actions in `allow`, or both.

| Step | Main fields and behavior |
| --- | --- |
| `shuffle` | Randomize `zone` using the game seed. |
| `first-player` | Use `mode` of `flip`, `choice` or `flip-choice` to determine who starts. |
| `start-effects` | Resolve start-of-game effects. With `shuffle_start_effect_decks`, reshuffle libraries those effects changed. |
| `draw` | Move `count` cards `from` one zone `to` another. A `schedule` can vary this by seat and turn. A `cap` limits the destination. |
| `mulligan` | Ask players about redrawing their opening hand. |
| `fill-damage` | Fill the damage zone using a fixed `count` or a primary unit's `stat`. |
| `unrest`, `return-attached` | Ready cards in a `zone`, or return attachments with `scope` of `active` or `all`. |
| `add-counter`, `copy-counter` | Add an `amount` to a `counter`, or copy a counter `from` one name `to` another. |
| `expire-bonuses` | Clear bonuses due to expire at this boundary. |

The `turn_rules` array can skip attacks or draws for a particular seat and turn. Set `max_actions_per_turn` between 1 and 100,000 to bound play within a turn.

### Actions and responses

Each entry in `actions` has a unique `name` used by phases and a `kind` that chooses its behavior.

- `play` moves a card from `from` to its kind's destination. Its `cost_stat` is paid from a `pay` counter or a `pay_rest` zone. To replace a card on a full board, specify a destination in `replace_on_play` and the affected `replace_zones`.
- `attack` compares a `stat`. Set `target_filter`, `target_player`, `target_primary_unit` and `fresh_units_wait` to limit attacks. Use `battle.on_tie` for equal values and `battle.attacker_destroyable` to decide whether the attacker can be lost.
- `attach` moves a resource from a `pool` to a unit. Specify the affected `stat`, `bonus` and `max_per_unit`.
- `activate` offers activated effects on eligible cards.

A response window names the action it follows in `after` and gives `responders` as `defender`, `actor` or `opponents`. Set `from`, `cost_stat` and the payment method. An optional `redirect` changes the attack target and a `counter` rule lets a card contribute its stat. A nested window uses `after_response_in` and `nest_limit`.

For example, [Dodge](examples/pebble-duel/cards/PEB-008.json) uses the following effect in Pebble Duel's attack window.

```json
{
  "trigger": "on-response",
  "window": "dodge-window",
  "actions": [{ "block": "cancel-action" }]
}
```

## Effects and timing

An effect names a `trigger`, optionally checks `conditions` and pays a `cost`, then runs its `actions` in order. Common triggers include `on-play`, `activate`, `on-attack`, `on-response`, `on-taken` and `end-of-turn`. Use `once_per_turn` for limits. To order simultaneous effects, set `trigger_priority` to `turn-player-first` and `trigger_order` to `choose`.

| Task | Operations and fields |
| --- | --- |
| Choose cards | A `filter` can restrict side, zone, kind, traits, flags and stats. A `chooser` decides who picks. Set `pick.min` and `pick.max` for exact or optional counts. `select_before_resolving` collects the full group before acting. |
| Pay a cost | Spend a counter, `tire_self`, `discard`, `rest` or `return_resources`. Use `either` for alternative payments. |
| Control the sequence | `check` can stop the remaining actions. `if` branches. `delayed` schedules later actions. |
| Change a card | `bonus`, `set-base` and `grant-flag` can last for a specified `duration`. Use `continuous` for effects evaluated while their conditions hold. |
| Move cards | `move`, `draw`, `play`, `remove`, `rest` and `ready` affect the position. A replacement such as `instead-of-destroy` can prevent the original operation. A prevented payment doesn't pay a cost. |
| Inspect a pile | `look-top` and `look-buffer` can keep identities private. `reveal-top` shows them publicly. `scoped_reveals` clears temporary reveals when the revealing effect finishes. |

### Damage and endings

Use `target_counter` for a direct loss of life or give a zone a `damage_zone` object. Its `to` field names the ordinary destination. Set `triggers` to allow taken-card effects.

```json
{
  "name": "charts",
  "visibility": "hidden",
  "ordered": true,
  "damage_zone": { "to": "scrap", "triggers": true }
}
```

Set `damage_batching` to `per-point` to handle each card before the next point, or `all-at-once` for a batch. A `check_in` zone can keep a pending card out of hand. An accepted card can move to `reveal_to` and then `finish_to` if its effect hasn't already moved it. See [leader battles](RULESET_OP.md) for an example.

The `end` object defines how play stops.

- `loss` lists counter thresholds such as `{"counter":"life","at_or_below":0}`. Use an empty array for a game without counter losses.
- `deck_out` can be `on-empty` or `on-draw` (also spelled `lose`). The latter waits until a required draw fails.
- `last_damage` can be `lose` or `survive-on-last`. The second protects a player from remaining points of the same hit when it takes the final damage card.
- `turn_limit` sets `turns` and can compare a `tiebreak_counter` or `tiebreak_zone`. The default `max_effect_steps` budget is 10,000 per action to bound loops.

## Board and card display

A pack can omit all display files. The [layout parser](../crates/tcggym-engine/src/layout.rs) checks a grid for one seat and the app mirrors it for the other seat. Use [the example layout](../tests/fixtures/onepiece/ruleset/layout.json) as a starting point.

| File | Fields |
| --- | --- |
| `ruleset/layout.json` | Set `layout_version` to 1. Give `columns` and `rows` relative weights. Each entry in `zones` names a `zone` and its zero-based `col`, `row` and spans. Choose `draw` from `row`, `fan`, `stack` or `pile`. Place the board and hand, or put the hand in a sidebar. Include `prompt` and `controls` when declaring `sidebars`. |
| `ruleset/card_face.json` | Set `card_face_version` to 1. Map `stats` to `cost`, `power`, `response_bonus` and `alternate_badge`. Use `colors` for frame colors, `resource_kinds` for resources and `terms` for prompt labels. |
| `ruleset/art_source.json` | Optional image metadata. The [parser](../crates/tcggym-engine/src/art_source.rs) checks `art_source_version`, `title`, HTTPS `url_template`, `extension` and optional `notice` and `max_bytes_per_image`. Use only material you have permission to distribute. |

## Views, saves and replays

The pack format is independent of the formats for [observations](../crates/tcggym-engine/src/observation.rs), [saves](../crates/tcggym-engine/src/save.rs) and [replays](../crates/tcggym-engine/src/replay.rs).

- A view shows one seat's visible cards, hidden counts, prompt and legal choices. Use `State::observe(seat)` for a serializable observation. Sampling from it gives a possible position. With secret deck lists, hidden cards are estimates.
- A save contains the full position, pending decisions and random generator state. Use `save_string()` and `State::load_save_str` to resume locally.
- An engine replay records the starting decks, seed and choices. Replaying checks the final result and fingerprint. Keep raw engine files private. [Room replays](GAME_STORAGE.md) use seat-specific views.

The engine computes a 64-bit FNV-1a fingerprint over the manifest, ruleset, cards, decks and formats sorted by path. The manifest fields `title` and `unofficial` and the display files are excluded. Even a formatting change to the ruleset can affect the fingerprint. Keep the original pack alongside recordings you need to open later.

## Rules families (knock-rummy)

Some games cannot be written as phases and actions: they share zones between players, grow scores across several hands, or score melds. A ruleset may instead name a built-in **rules family** and set its options. A family is a game mechanic, never a game id.

A ruleset that names a family holds only these keys (anything else is refused):

```json
{
  "id": "gin-rummy", "version": "0.1.0", "players": 2,
  "family": {
    "name": "knock-rummy",
    "hand_size": 10, "knock_limit": 10,
    "gin_bonus": 25, "undercut_bonus": 25,
    "line_bonus": 25, "game_bonus": 100, "shutout_game_bonus": 200,
    "target_score": 100, "void_at_stock": 2, "layoff_after_gin": false
  }
}
```

`knock-rummy` is a two-player draw-and-discard game with sets (3 or 4 of a rank) and runs (3 or more of a suit, aces low). Options (all optional, defaults shown above): `hand_size` 5 to 10; `knock_limit` is the most deadwood a knock may leave (0 means only going out with none); the bonus values are whole points from 0 to 10000; `target_score` ends the match at that many points, and `null` plays a single scored hand (then there are no game or line bonuses); `void_at_stock` voids a hand when the stock is down to that many cards after a plain discard; `layoff_after_gin` lets the defender lay off after gin.

Pack files for the family: `manifest.json`, the ruleset above, `cards/<id>.json` for the 52 standard cards and `decks/<id>.json` listing all 52 once. Card ids are `A 2 3 4 5 6 7 8 9 10 J Q K` followed by `S H D C`, for example `AS`, `10H`, `QD`. A card file has `id`, `name`, `rank` (1 to 13) and `suit` (`S`, `H`, `D` or `C`) and optional `text`; rank and suit must agree with the id. The loader checks that the cards are exactly the standard deck. Ordinary packs are unaffected: their hashes, saves and replays are unchanged.

Choices are the existing `Choice` kinds. By phase (`View.phase`): `offer-upcard` (`Mode 1` take the upcard, `Pass`), `draw` (`Mode 0` stock, `Mode 1` discard pile), `discard` (`Select` a card to discard, or `Answer yes` to start a knock), `knock-discard` (`Select` the face-down discard, or `Answer no` to go back), `lay-off` (`Select` a card to lay off, `EndPhase` when done), and `match-over`.

A family game adds optional fields to the view, all absent for ordinary packs: `table` (the `stock` zone with only a count, and the `discard` zone, bottom to top), `deal` (hand number, dealer, target score, knock limit), `melds` (the viewer's own best arrangement), `round` (the latest hand: knock card, melds with laid-off cards, deadwood, score lines, winner, scores; deadwood and melds appear only once revealed) and `tally` (final totals when a match to a target ends). Each player has the counters `score` and `hands-won` and a `hand` zone whose cards only its owner sees. A finished match ends with the reason `score`.

A save of a family game stores the seed, the decks and the recorded choices; loading plays them again and checks the fingerprint. An observation of a family game is the view with the other fields left at their defaults; it cannot be sampled into a full state.
