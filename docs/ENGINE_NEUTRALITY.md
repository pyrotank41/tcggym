# One engine, one ruleset per game

The same `Game::load` and `State` power One Piece and the tiny example in the author guide. A pack supplies the zone names, phases, cards, options and win conditions. The engine supplies reusable rules operations. There is no game-ID check in the rules core, and the WebAssembly bridge does not run a different rulebook.

| Old vocabulary | Prefer in new packs | Concept |
| --- | --- | --- |
| `roles.leader`, `roles.resources`, `roles.stage` | `roles.primary_unit`, `roles.resource_deck`, `roles.support_zone` | A designated unit, a supply of resource cards, and a place for noncombat fixtures |
| `target_leader`, `colors_match_leader` | `target_primary_unit`, `colors_match_primary_unit` | Attack and deck-building options for the designated unit |
| `look-life`, `arrange-life`, `take-life` | `look-buffer`, `arrange-buffer`, `take-buffer` | Inspect, rearrange or move cards from a damage buffer |
| `life`, `turn_life`, `face_up_life` | `buffer_cards`, `turn_buffer`, `face_up_buffer` | Move or turn buffer cards as a cost; redirect a face-up buffer card when damaged |
| `on-life-left`, `on-life-empty`, `no-life-to-hand`, `reveal-top` from `life` | `on-buffer-left`, `on-buffer-empty`, `no-buffer-to-hand`, `reveal-top` from `damage-buffer` | Events, restrictions and reveal operations for the buffer |
| `on-ko`, `on-battle-ko`, `instead-of-ko`, `instead-of-ko-in-battle` | `on-card-destroyed`, `on-destroy-in-battle`, `instead-of-destroy`, `instead-of-destroy-in-battle` | Observe another card's destruction, react to destroying a combat opponent, or replace destruction. `on-destroyed` still means **this** card was destroyed. |
| `banish` | `discard-damage-cards` | Send struck buffer cards straight to the discard pile, without their taken-card effects |
| `battle_end_steps`, `damage_one_at_a_time` | `resolve_battle_in_steps`, `damage_batching: "per-point"` or `"all-at-once"` | Choose whether battle cleanup has separate timing and whether damage allows an interruption per point |
| `attack-cost-discard` + `amount` | `attack-cost` + `cost` | An extra payment before the attack, using the same cost parts as effects |
| `card_face.stats.life`, `card_face.stats.counter` | `alternate_badge`, `response_bonus` under `card_face.stats` | Optional display slots; the pack picks which stat each shows |

Earlier spellings still load. Replacing one with an equivalent spelling can change the pack hash. Keep the original files for existing saves and replays.

## Examples and limits

[Pebble Duel](examples/pebble-duel/RULES.md) uses a life counter. The [One Piece fixture](../tests/fixtures/onepiece/) uses a damage buffer. Neither requires a separate engine.

A pack combines operations the engine already supports. Simultaneous decisions, shared zones, multiple damage buffers per player or new combat systems may require engine changes. See the [author guide](GAME_AUTHORS.md#known-limits) for workarounds.

## Rules families

The data-driven format cannot describe every card game. A ruleset may name a built-in rules family (see [Format V0](FORMAT_V0.md#rules-families-knock-rummy)) and configure it with options. Families are keyed by mechanic, never by game id: Gin Rummy is the `knock-rummy` family with its option values, and a variant such as straight gin is an option change. The rest of the engine (`Game`, `State`, `View`, `Observation`, saves, replays, hashes) is shared; `State` hands the work to the family when the game has one.
