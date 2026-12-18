# tcggym-engine

The Rust rules engine runs a game from [pack data](../../docs/FORMAT_V0.md). The caller handles files, clocks and networking. The same engine builds for WebAssembly.

1. Read the pack into relative path and JSON text pairs and pass them to `Game::load`.
2. Create a `State` with the game, a seed and one legal deck ID per seat.
3. While the game is running, ask `decision_maker()` who must act. Give that seat its `observe(seat)` result and the available `legal_choices()`. Apply one choice with `apply`.
4. Read `result()` after the game. Keep the original pack to check the replay.

From the repository root, run the [Pebble Duel](../../docs/examples/pebble-duel/RULES.md) tests or try the [program example](../../docs/PROGRAM_EXAMPLE.md).

```sh
cargo test --locked -p tcggym-engine --test examples_pebble
cargo run --locked -p tcggym-engine --example random_program -- docs/examples/pebble-duel 20
```

See [Make your first game](../../docs/QUICKSTART_NEW_GAME.md) to change a card and play it from the terminal.
