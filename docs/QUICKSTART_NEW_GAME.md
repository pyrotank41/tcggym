# Make your first game

Start with [Pebble Duel](examples/pebble-duel/RULES.md). Two players start at five life with ten cards each. You'll make a copy, double the damage on one card and check that you can replay a game with the new rules. All you need for the command line is stable Rust with Cargo. Run the commands from the repository root.

Every game can use online rooms, chat, replays, records, apps and beta channels. Start locally, then [declare room support](GAME_AUTHORS.md#online-rooms) when you have tested your game for compatibility.

## 1. Copy and check the game

```sh
cp -R docs/examples/pebble-duel my-game
cargo run --locked -p tcggym-cli -- support --pack my-game
```

You should see eight card IDs. An unverified card can still be played. A card marked `needs-block` uses an operation the engine doesn't implement and can't go in a playable deck.

Give your copy its own identity. In [manifest.json](examples/pebble-duel/manifest.json), change `game` to `river`, `pack_id` to `river-pack` and `title` to `River Duel`. In [ruleset/ruleset.json](examples/pebble-duel/ruleset/ruleset.json), change the top-level `id` to `river-rules`. Leave the card kind `pebble` alone. Keep the ruleset's `version` equal to the manifest's `ruleset_version`.

## 2. Change a card

Replace the contents of your copy of [cards/PEB-006.json](examples/pebble-duel/cards/PEB-006.json) with this definition.

```json
{
  "id": "PEB-006",
  "name": "Spark Pebble",
  "kind": "pebble",
  "stats": { "power": 1, "cost": 2 },
  "effects": [{
    "trigger": "on-play",
    "actions": [
      { "block": "damage", "counter": "life", "amount": 2, "who": "opponent" }
    ]
  }],
  "text": "When played, the opponent loses 2 life.",
  "verified": null
}
```

The `damage` block changes the game. The `text` tells players what to expect. Keep the filename and ID together so the [Grey deck](examples/pebble-duel/decks/grey.json) still finds Spark Pebble. Play it against an opponent at five life and check that their life drops to three.

## 3. Play and replay

```sh
cargo run --locked -p tcggym-cli -- support --pack my-game
cargo run --locked -p tcggym-cli -- play --pack my-game --games 20 --seed 1
cargo run --locked -p tcggym-cli -- play --pack my-game --seat 0 --decks grey,sand --seed 7
```

The batch plays both sides at random. The last command lets you play Grey from seat zero. To use the desktop instead, [start the app](../README.md#desktop-app), choose **Load a game folder** on Home and select the `my-game` folder containing the manifest.

Record a separate random game and check it against the same pack.

```sh
cargo run --locked -p tcggym-cli -- play --pack my-game --games 1 --seed 7 --record g.replay.json
cargo run --locked -p tcggym-cli -- replay g.replay.json --pack my-game
```

The replay command checks the choices and final result. Keep the recording outside the pack. Save a copy of the matching pack before making more changes.

## 4. Make it yours

Try changing the initial `life` counter, the capacity of the `field` zone or the opening `draw` count. Change one thing at a time and rerun the checks. Update your copy of the written rules too.

See the [author guide](GAME_AUTHORS.md) for costs, triggers and limits, the [format reference](FORMAT_V0.md) for fields, and [Connect a program](PROGRAM_EXAMPLE.md) to try a different opponent.
