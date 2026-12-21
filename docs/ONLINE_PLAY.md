# Online play

Any game can [declare online rooms](GAME_AUTHORS.md#online-rooms). Its maker is responsible for compatibility. The desktop shows a local play note if rooms are unavailable. For a supported game, sign in under **Settings** and accept the current agreement. Open the game and choose **Play → Play a friend → Online room**. The host and guest need the same release, card list and format as the referee. The desktop can fetch missing versions from a configured signed feed. Choose a format and deck and create a room or enter a friend's room code. If all 30 rooms are in use, the app shows that you're in the queue and asks again every 20 seconds, which keeps your place. Choose **Stop waiting** to give it up.

In a friend room, **Create room** and **Join** mark you ready. Use **Copy** to send the code to your friend. The game starts when both players are ready. Before it starts, choose **Change deck** to take back your confirmation or **Leave room** to exit. The creator can change the clock until a friend joins. After a deck or clock change, both players must confirm again. Older versions may still ask players to select **Ready** when they join.

To [invite a registered program](SEAT_API.md#invite-a-registered-program), open **More ways to play** on the game’s Play tab. Choose **Add to Play**, then select the saved listing. Pick a format and deck, check the opponent and select **Start**.

The [hosted referee](../deploy/rooms/README.md) deals the cards, checks each choice and keeps the clock. It sends each player only what their seat can see. The desktop keeps one room open at a time across games and channels. Select **In a room** next to your account to return from any game page. You can practice locally while waiting. Once the online match starts, return to it or leave before starting another game. When the referee is busy or has trouble, the app says so in plain words and offline play keeps working. See the [capacity tests](LOAD_TEST.md) before raising the room limit.

## Try a local room

Use a development build without account configuration. Install the [desktop prerequisites](../README.md#desktop-app), PostgreSQL tools with pgcrypto, OpenSSL and Python 3. If `pg_config` isn't on your path, set `PG_BIN` to the directory containing `initdb`.

From the repository root, start the [test script](../scripts/test-room-postgres.sh) in one terminal. It runs Cargo offline, so fetch the dependencies first.

```sh
cargo fetch --locked
scripts/test-room-postgres.sh --serve
```

Leave it running. The script creates a temporary database and deletes its games when it stops. Without `--serve`, it runs the database and recovery tests instead.

In a second terminal, from the same directory, run the following after `npm ci`.

```sh
export TCGGYM_LOOPBACK_TEST=1
npm run dev
```

1. In **Settings → Play**, enable **Show the advanced panel**. Choose **Play → Play a friend → Online room** and pick a format and deck.
2. Keep the address `127.0.0.1:8787`, choose a deck and select **Create room**. The 12-character code works once. An idle waiting room expires after ten minutes.
3. Open another development instance with the same flag. On macOS, run `TCGGYM_LOOPBACK_TEST=1 ./target/debug/tcggym-desktop` from the root in another terminal. The instances share a local profile. Choose the same game, enter the code and select **Join room**.
4. Check that the game starts automatically when the second player joins. Desktop rooms between people reveal final card lists by default. To check this setting from a client, read `status.post_game_reveal` through the [Seat API](SEAT_API.md).

To try a program opponent, choose **Play a program**, pick a format and deck, select **Create room for a program** and replace `CODE` with the room code in this command.

```sh
env -u TCGGYM_PROGRAM_ACCESS cargo run --locked -p tcggym-server --features hosted-game -- program CODE onepiece-ruleset test-green
```

The example supplies its own deck and confirms automatically. See [Connect a program](PROGRAM_EXAMPLE.md) for the desktop connection and [Seat API](SEAT_API.md) for requests and replies.

## During play

The host fixes the [game version and format](GAMES.md#rooms) when creating a room. Joining clients check the invitation and fetch a missing signed version from the publisher. The referee checks the engine, catalog, rules and deck format before dealing. A rematch keeps the seat types and final reveal setting and uses a new deal. Neither seat can load a save, undo a move or submit its own result.

Choose Off, Store, Championship or Custom before play. The clock follows the person making the decision, including a response on the other player's turn. A lost connection can pause the clock after five seconds, up to 90 seconds total per seat. Referee downtime is paused.

Keep the app open if the connection drops and select **Reconnect to match**. For hosted rooms, the desktop keeps the seat key in the system credential store. Reopen the app with the same account on this computer to return while the seat is still available. Closing the app does not extend the grace period. Leaving explicitly clears the saved seat. Local program connections close with the app. To resume after a referee restart, use the same database, engine, packs and port. Stopping the temporary test script removes its database.

## After the game

The result stays over the final board until you choose what to do. Select **Watch replay** or **Back to Play**. For an installed app, **Play again** returns to the opponent step with the same format and deck. Press Escape or close the result to inspect the board. **Match menu** lets you reopen the result or return to Play.

If the room replay can no longer open, the desktop can show the positions it received for your seat during this session. This view can skip moves between checks. It stays in memory and cannot switch seats. The same option is available when the local tournament clock ends a game before the engine records a result.

For games with individual player zones, **Opponent’s cards** can show the opponent's deck list, final hand and remaining Life by default. The room creator can disable this before play through the [Seat API](SEAT_API.md). Earlier replay steps still show only what your seat could see at that point. The reveal setting and community sharing are separate.

The first time you start a named app, agree to its maker's terms before the invitation goes out. During play it sees only its own seat. Once the game ends it can request the complete game. For a manual connection by code, sharing still requires a separate choice at confirmation. See [game storage](GAME_STORAGE.md).

In an online game, type at the bottom of the log and press Enter. Both seats receive your message. Set an optional public chat name in **Settings → Play** or leave it blank to use your seat number. Messages are saved with the game and appear between events when you watch a replay. **Mute** hides the other seat’s messages for this game. Turn off **Chat** under **Settings → Play** to hide incoming messages and the input. See [game storage](GAME_STORAGE.md).

While signed in, open **Replays** and choose **Show online games**. A finished game stays in history after the 30-day [download window](SEAT_API.md#download-a-replay) closes. You can open a saved file offline. The program always downloads its own view. The person who invited a named app or shared a game with a manually connected program can download both views.

## Accounts and transport

The local test uses plain HTTP on loopback. Use only a trusted listener on your own computer. The test mode requires the explicit flag, a debug build, a database marked for testing and no account configuration. The online service requires [verified access](ACCOUNTS.md) and holds its own database credentials. The separate [desktop program connection](PROGRAM_EXAMPLE.md) uses a temporary local referee without a database.
