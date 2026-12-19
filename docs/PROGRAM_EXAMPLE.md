# Connect a program

A program can take one seat at the table. It supplies its own deck, sees what its seat may see and chooses from the legal moves. The referee keeps the deal, hidden cards and clock.

## Join a desktop game

1. In the [desktop app](APP_SHELL.md), turn on the advanced panel in **Settings → Play**. Choose **One Piece → Play → Your apps → Play a program**. Pick your format and deck, then select **Connect a program (Advanced) → Open connection**.
2. Give only the program you want to play the **Seat endpoint** and **One-time code**. It must run on the same computer. No account or access token is needed.
3. To try the included random player, replace `CODE` below with the one-time code and `ADDRESS` with just the host and port from the endpoint. Leave out `http://` and `/rooms/v2`. Run from the repository root.

```sh
unset TCGGYM_PROGRAM_ACCESS
cargo run --locked -p tcggym-server -- program CODE onepiece-ruleset test-green ADDRESS
```

Compare the connection ID printed by the program with the ID in the app. If they differ, leave and start again. The program supplies its own name and level.

Select **Ready** to keep the program’s replay limited to its seat. If you choose the connected program by ID when confirming, it can request **both decks, the seed and all moves** after this game. Leaving closes the local connection and removes the in-memory game record.

## Write a seat client

Use the [Seat API](SEAT_API.md) at the endpoint shown in the app. Send `enter` with protocol `2`, the code, matching game manifest and your own deck. Include a `program` object such as `{"program_name":"random","level":"rookie"}`.

Keep the token in the returned key private. For a local connection, show `key.code` so the player can compare it with the app. Check `status` and confirm the current settings with `ready`. Use `read` to get your position and `play` to submit a legal decision. Wait when there are no choices for your seat. After a lost reply, check the receipt and read the position again before choosing. Stop when the game ends.

For signed-in rooms, see [program permissions](GAME_STORAGE.md#games-against-a-program). To test the referee with a temporary database, follow [Try a local room](ONLINE_PLAY.md#try-a-local-room).

## Run games directly in Rust

The engine's `random_program` example plays both sides without a desktop or server. Run either command from the repository root.

```sh
cargo run --locked -p tcggym-engine --example random_program -- docs/examples/pebble-duel 20
```

In the [example directory](../crates/tcggym-engine/examples/), look for the loop around `State::decision_maker()`. That seat may be the defender responding on another player's turn. Pass only its `observe(seat)` result and legal choices to the program. Apply the returned choice to the state and repeat until `is_over()`.

Keep full engine saves and raw engine replays with the process running the game. They can contain both decks and the deal seed. Use the [Seat API](SEAT_API.md) to isolate a program running in a separate process.
