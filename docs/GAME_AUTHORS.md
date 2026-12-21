# Write a game pack

Start with [Pebble Duel](examples/pebble-duel/RULES.md), a small JSON pack for the [quickstart](QUICKSTART_NEW_GAME.md). Copy the folder, give the game and rules their own IDs and change one rule at a time. This example lives only in the docs. See [game builds and updates](GAMES.md) for how TCGgym verifies One Piece.

## Label an unofficial game

Set `"unofficial": true` at the top level of the game’s `manifest.json` to show an **Unofficial** label beside its name on Home and in the game header. The room indicator shows it when space allows. Keep the game’s name in `title`. The label applies to the whole game, including its formats and card lists.

Omitting the field or using `false` hides the label. A missing label makes no claim about publisher approval. The label is independent of package verification and online support. For a published pack, include it in a new rules release. Engines before 0.3.6 reject the new field. Set `min_engine` to `0.3.6` or later for the release.

## Online rooms

Every TCGgym feature is available to every game. As the game maker, you decide which capabilities to declare and you are responsible for compatibility. Offline play, saves and local replays work without a room declaration.

For a two-player game, add `"online_rooms": true` at the top level of `manifest.json`. Use a JSON boolean. Omit the field or set it to `false` for local play. A [small table of older releases](GAMES.md#legacy-room-declarations) supplies missing declarations for existing signed packs.

The same setting enables room chat, online records and replays, and program seats, including local program connections. Before publishing, test each seat with the [seat API](SEAT_API.md). Check what players see during play and after a concession or timeout. The referee checks seat count, the exact game files and deck legality. Games without player zones skip the final hand reveal.

Rooms do not require any particular scoring system. If your two-player game uses the tournament clock with Life tiebreaks, add `"life_tiebreaks": true` separately. After extra time the clock compares remaining Life, cards in the deck, characters on the board and finally who last removed Life. It requires a damage zone for each player.

Give the changed pack a new version. The operator must install the matching release on the referee. Loading a folder never uploads a game. Mark test formats with `"beta": true` in the format file. Beta rooms and their records stay on the beta channel.

## Files and names

| Path | Contents |
| --- | --- |
| `manifest.json` | Game and pack IDs, `format: 0`, pack version, matching `ruleset_version`, provenance, license and art mode |
| `ruleset/ruleset.json` | Seats, stats, zones, rules, and the conditions for ending play |
| `cards/<id>.json` | One definition per card. Its filename must match its `id`. The `text` is player-facing; only structured rules change play. |
| `decks/<id>.json` | A legal starting list of `{ "id": "...", "count": 2 }` entries. Include off-deck starting cards and resource cards. |
| `formats/`, `ruleset/layout.json`, `ruleset/card_face.json` | Optional legality overrides, board layout and presentation hints |

Use your own words for the names of zones, cards, kinds, phases, actions, windows, stats, and flags. The engine matches those words as declared; it doesn't give a zone special behavior because of its name. Keep stable IDs and keep old pack bytes available if you want existing saved games and replays to load. Editing a rules file can change its fingerprint even if you only replace a legacy spelling.

## Zones, roles and kinds

Declare each zone's `visibility` (`public`, `owner`, or `hidden`), and whether order or readiness matters (`ordered`, `restable`). Give a zone a `capacity` if it limits entry. Map the four required roles `library`, `hand`, `trash`, and `board` to different zones. The board holds combat cards. `primary_unit` is an optional public zone for the designated starting unit; `support_zone` is an optional public play zone whose cards don't fight; `resource_deck` is an optional separate supply of cards.

Each `kind` says where cards `play_to` and may say where they `start_zone`. For example, `{ "name": "gust", "play_to": "rigging", "start_zone": "wind-bank" }` starts gusts outside the library. Use `deck_rules.kind_limits` to require one pilot and a fixed number of gusts, and `min_size`, `max_size` and `max_copies` for the whole deck. `colors_match_primary_unit` and format files are optional legality rules.

To make damage consume cards, declare a zone such as:

```json
{"name": "charts", "visibility": "hidden", "ordered": true,
 "damage_zone": {"to": "scrap", "triggers": true}}
```

The engine moves damaged cards to `scrap`, not necessarily the hand. Set `damage_batching` to `per-point` to finish each taken-card question before the next point, or leave it at `all-at-once` to move the batch first. `{"step":"fill-damage","count":4}` seeds the buffer during setup; the `stat` form reads the starting primary unit instead. The buffer is optional: another game can let attacks subtract a numeric counter and declare a loss threshold in `end.loss`.

## Turns and responses

`setup` runs once per seat; `phases` run in order. Automatic steps include `shuffle`, `draw`, `unrest`, `add-counter` and `expire-bonuses`. For instance, a `draw` from `wind-bank` to `rigging` with `count: 1` and `cap: 3` restocks rigging. A phase's `allow` list names player actions from the ruleset (`play`, `attack`, `attach`, or `activate`). Give each action its own `name`. A `play` must pay with exactly one of a numeric `pay` counter or a `pay_rest` zone whose cards get exhausted (there is no free play yet; see "Known limits"). An `attack` chooses a stat, eligible attackers and targets, what hitting a player does, and the battle tie rule.

Windows are declared separately: `after` names the initiating action, `responders` chooses who can respond, and `from` and payment fields say which cards can answer. A card uses a window with `"trigger": "on-response", "window": "brace"`. A redirect or a discard-for-defense option is optional; neither is a required phase. Choose a `turn_limit`, a tiebreak, and deck-out/damage timing in `end` so a game can finish.

## Effects, filters, costs and statuses

Effects start from a `trigger`, such as `on-play`, `activate`, `on-taken`, `end-of-turn`, or `instead-of-destroy`. First check `conditions`; then pay any `cost`; then execute the `actions` in order. A block such as `draw` does one thing. `check` can stop the remainder, `if` can branch, and `delayed` can keep a list of blocks until a later timing point. Use `find` for a search, `look-top` for a private look, and `reveal-top` for a public reveal. Looking and revealing are not interchangeable: test what each seat can see while a prompt is open.

```json
{"trigger":"activate", "cost":{"tire_self":true},
 "conditions":[{"cond":"zone-count","zone":"charts","op":">=","value":1}],
 "actions":[{"block":"look-buffer","whose":"self"},
            {"block":"delayed","actions":[{"block":"draw","count":1}]}]}
```

Filters choose which cards count: `side`, `zone` or `zones`, kinds, stat comparisons, printed tags, readiness and flags. A block that chooses cards can set a `chooser` or a `pick` range to state who chooses and how many. For example, `{"zone":"channel","side":"self","kind":"skiff"}` limits a target to friendly skiffs. Conditions instead ask a true/false question such as whether a counter or zone has reached a threshold. A replacement trigger means “instead of,” not “after”: use `instead-of-destroy` with a cost to let a player save a piece before it leaves.

`cost` objects can spend counters, rest cards, discard filtered hand cards, move cards, spend buffer cards or return resources. `either` lists alternative single parts. This is the same format for the `cost` on an effect and the `cost` on an `attack-cost` flag:

```json
{"name":"pump-fed", "meaning":"attack-cost",
 "cost":{"counter":"pressure","amount":1,
         "either":[{"return_chosen":{"count":1}},
                   {"discard":{"count":1,"filter":{"traits":{"any":["chartwork"]}}}}]}}
```

Declare a flag's engine `meaning` in the ruleset, then print the flag on a card or grant it using `grant-flag` with a `target` and `duration`. A `keyword` meaning is a descriptive tag for filters. A `cannot-be-destroyed-by-opponent-effects` flag is active protection; `skip-refresh` prevents readying at refresh. Use the name players see (`braced`, for example), not a hard-coded card or game name. Typed attack-cost flags can be printed on a fighter or granted for a duration. They are paid before attack responses open. Test compound costs whose parts can compete for the same cards: if the earlier parts leave no way to pay a later part, the attack isn't declared and those payments aren't undone.

## Check the pack

```sh
cargo run --locked -p tcggym-cli -- support --pack docs/examples/pebble-duel
cargo run --locked -p tcggym-cli -- play --pack docs/examples/pebble-duel --games 40 --seed 1
cargo run --locked -p tcggym-cli -- play --pack docs/examples/pebble-duel --seat 0 --seed 7
```

Use the loader's file and field errors to fix bad references. A card marked `needs-block` isn't playable in a deck. A successful load does not prove the card text matches the rules: write scripted games for interactions, seed random games in both seats, and round-trip saves and replays while a payment or hidden question is open. A program or UI should consume `view`/`observe` and choose from `legal_choices`; never send a seat an engine save, which contains both decks and hands.

[Format V0](FORMAT_V0.md) has the field reference. See [Engine Neutrality](ENGINE_NEUTRALITY.md) for the names to prefer and mechanics still outside the engine.

## Adding your own cards locally (unsupported)

TCGgym is open, so you can try home-made or rumoured cards on your own computer. TCGgym does not support, verify or distribute such cards, and they never enter the signed One Piece game or its updates.

1. Copy the [included One Piece game](../tests/fixtures/onepiece/) to a private folder outside any Git checkout. Move the files under `test-cards/` up one level so the folder has `cards/` and `decks/`.
2. Add one JSON file per card under `cards/`, named after its `id`. Use the [card fields](FORMAT_V0.md#card-files) and the effect blocks described above. The [invented test cards](../tests/fixtures/onepiece/test-cards/cards/test/) show the shape, for example `TC-R01.json`. Use your own made-up numbers, such as `HOME-001`.
3. Add `"status": "preview"` to each of your cards. Standard and Extra Regulation then reject them with a clear reason. To play them, copy a dated Standard file under `formats/` to a new ID and name, and add `"allow_preview": true`.
4. Run `cargo run --locked -p tcggym-cli -- support --pack /path/to/folder` to check the cards. Then choose **Load a game folder** on Home.

Give the copy its own game and pack IDs before loading it. A folder game has no verified badge or automatic updates. It can [opt in to rooms](#online-rooms) like any other game.

## Known limits

These are things the engine cannot express directly today. Each has a workaround that was tested on a small made-up game.

1. **Every play pays something.** A `play` action needs `pay` (a counter) or `pay_rest` (a restable zone); there is no free play. Workaround: declare an energy-style counter and give the cards cost 0, or give players a counter that refills each turn.
2. **`roles.board` is required and its zone must be `restable`**, even in a game with no attacking. Workaround: set `"restable": true` on the board zone and never rest anything.
3. **Effects cannot raise a counter.** The `damage` block only lowers a counter (its `amount` must be greater than 0), and counters rise only through the automatic `add-counter` phase step. A "first to N points" game cannot be written directly. Workaround: count points as cards in a zone and end the game with a `check` on `zone-count` followed by `{"block":"win"}`.
4. **All zones belong to one player.** There is no shared market row, center deck or neutral zone, so games built around a shared supply do not fit yet.

Other things to know: only `play`, `attack`, `attach` and `activate` exist as player actions (`activate` is the escape hatch for abilities), and `end.turn_limit.tiebreak_zone` / `end.loss: []` are accepted but described only in the Format V0 reference.

## Games that need a built-in family

If your game is a draw-and-discard meld game (set and run melds, knocking), you may not need to write phases at all: name the `knock-rummy` family in the ruleset and set its options, as the Gin Rummy pack does. See [Rules families](FORMAT_V0.md#rules-families-knock-rummy). Other mechanics still go through the ordinary format described above.
